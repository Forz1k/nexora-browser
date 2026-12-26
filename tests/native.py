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
            if self.p.poll() != None:
                raise RuntimeError(f"Exited {self.p.returncode:#x}")
            return visible(self.p.pid)

        self.h = wait(ready)[0]
        self.ms = round((time.perf_counter() - start) * 1000, 1)
        self.edit = self.control(14)

    def control(self, i):
        return g.GetDlgItem(self.h, i)

    def text(self, i):
        h = self.control(i)
        b = ctypes.create_unicode_buffer(8193)
        ctypes.windll.user32.SendMessageW(h, c.WM_GETTEXT, len(b), b)
        return b.value

    def click(self, i):
        g.SendMessage(self.control(i), c.BM_CLICK, 0, 0)
        time.sleep(0.09)

    def go(self, url):
        g.SendMessage(self.edit, c.WM_SETTEXT, 0, url)
        self.click(5)

    def close(self):
        if self.p.poll() is None:
            g.PostMessage(self.h, c.WM_CLOSE, 0, 0)
            self.p.wait(timeout=30)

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
