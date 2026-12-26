"""Win32 test driver. All messages and captures are scoped to the spawned test window."""

import ctypes
import pathlib
import subprocess
import time

import win32con as c
import win32gui as g
import win32process as wp
import win32ui
from PIL import Image

ctypes.windll.user32.SetProcessDPIAware()
_send_timeout = ctypes.windll.user32.SendMessageTimeoutW
_send_timeout.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_size_t, ctypes.c_ssize_t,
                           ctypes.c_uint, ctypes.c_uint, ctypes.POINTER(ctypes.c_size_t)]
_send_timeout.restype = ctypes.c_ssize_t
SMTO_ABORTIFHUNG = 2


def send_bounded(hwnd, msg, wparam=0, lparam=0, timeout_ms=3000):
    """Send only to a caller-verified QA control; pointer storage lives through reply."""
    if not hwnd or not g.IsWindow(hwnd):
        raise RuntimeError("QA control no longer exists")
    buffer = ctypes.create_unicode_buffer(lparam) if isinstance(lparam, str) else None
    ptr = ctypes.addressof(buffer) if buffer is not None else lparam
    result = ctypes.c_size_t()
    if not _send_timeout(hwnd, msg, wparam, ptr, SMTO_ABORTIFHUNG, timeout_ms,
                         ctypes.byref(result)):
        raise TimeoutError("QA control timed out or closed")
    return result.value


exe = pathlib.Path("target/release/nexora.exe").resolve()


def wait(check, timeout=8):
    until = time.monotonic() + timeout
    while time.monotonic() < until:
        v = check()
        if v:
            return v
        time.sleep(0.025)
    raise TimeoutError("Window or requested state was not observed")


def visible(pid, cls="NexoraFoundation"):
    results = []

    def visit(h, _):
        if (
            g.IsWindowVisible(h)
            and wp.GetWindowThreadProcessId(h)[1] == pid
            and (not cls or g.GetClassName(h) == cls)
        ):
            results.append(h)

    g.EnumWindows(visit, None)
    return results


class Browser:
    def __init__(self, profile="--qa"):
        start = time.perf_counter()
        self.p = subprocess.Popen([exe, profile])

        def ready():
            if self.p.poll() is not None:
                raise RuntimeError(f"Exited {self.p.returncode:#x}")
            return visible(self.p.pid)

        try:
            self.h = wait(ready)[0]
            self.ms = round((time.perf_counter() - start) * 1000, 1)
            self.edit = self.control(14)
            if not self.edit:
                raise RuntimeError("Address control missing")
        except BaseException:
            # Popen retains the original Windows process handle, not a name/PID lookup.
            if self.p.poll() is None:
                self.p.kill()
                self.p.wait(timeout=5)
            raise

    def control(self, i):
        return g.GetDlgItem(self.h, i)

    def text(self, i):
        h = self.control(i)
        b = ctypes.create_unicode_buffer(8193)
        send_bounded(h, c.WM_GETTEXT, len(b), ctypes.addressof(b))
        return b.value

    def click(self, i):
        send_bounded(self.control(i), c.BM_CLICK)
        time.sleep(0.09)

    def go(self, url):
        send_bounded(self.edit, c.WM_SETTEXT, 0, url)
        self.click(5)

    def close(self):
        if self.p.poll() is None:
            g.PostMessage(self.h, c.WM_CLOSE, 0, 0)
            try:
                self.p.wait(timeout=15)
            except subprocess.TimeoutExpired:
                self.p.kill()
                self.p.wait(timeout=5)
                raise RuntimeError("QA shell did not exit gracefully") from None

    def shot(self, file):
        l, t, r, b = g.GetWindowRect(self.h)
        dc = g.GetWindowDC(self.h)
        src = win32ui.CreateDCFromHandle(dc)
        dest = src.CreateCompatibleDC()
        bitmap = win32ui.CreateBitmap()
        bitmap.CreateCompatibleBitmap(src, r - l, b - t)
        dest.SelectObject(bitmap)
        assert ctypes.windll.user32.PrintWindow(self.h, dest.GetSafeHdc(), 2)
        Image.frombuffer(
            "RGB", (r - l, b - t), bitmap.GetBitmapBits(True), "raw", "BGRX", 0, 1
        ).save(file)
        g.DeleteObject(bitmap.GetHandle())
        dest.DeleteDC()
        src.DeleteDC()
        g.ReleaseDC(self.h, dc)


if __name__ == "__main__":
    import psutil
    import server

    pathlib.Path("qa").mkdir(exist_ok=True)
    s, url = server.start()
    app = Browser()
    try:
        time.sleep(0.5)
        print(
            app.ms,
            app.text(100),
            len(psutil.Process(app.p.pid).children(recursive=True)),
        )
        app.shot("qa/start.png")
        app.go(url + "/demo")
        wait(lambda: app.text(100) == "Nexora demo", 20)
        time.sleep(1.0)
        print(
            app.text(100),
            app.text(14),
            s.hits,
            len(psutil.Process(app.p.pid).children(recursive=True)),
        )
        app.shot("qa/demo.png")
    finally:
        app.close()
