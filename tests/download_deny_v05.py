"""Hosted-only regression for the current deny policy. NOT positive qualification of file delivery."""
import ctypes as C
from ctypes import wintypes as W
from contextlib import contextmanager
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import secrets
import stat
from threading import Lock, Thread
import time
from uuid import UUID
from native import Browser, exe, g, wait
from shield_windows import ensure_mode


def known_downloads():
    # Windows FOLDERID_Downloads. No change to known folders, registry, WebView profile or SmartScreen.
    fid = (C.c_ubyte * 16).from_buffer_copy(UUID("374DE290-123F-4565-9164-39C4925E467B").bytes_le)
    out = C.c_void_p()
    folder = C.windll.shell32.SHGetKnownFolderPath
    folder.argtypes = [C.c_void_p, W.DWORD, W.HANDLE, C.POINTER(C.c_void_p)]
    folder.restype = C.c_long
    free = C.windll.ole32.CoTaskMemFree
    free.argtypes, free.restype = [C.c_void_p], None
    try:
        if folder(C.byref(fid), 0, None, C.byref(out)) != 0 or not out.value:
            raise RuntimeError("KnownFolder Downloads unavailable")
        p = Path(C.wstring_at(out.value))
    finally:
        if out.value:
            free(out)
    # Reject redirected/network/reparse folders. Look at metadata of path components only.
    profile = Path(os.environ["USERPROFILE"])
    if not p.is_absolute() or p.drive.startswith("\\\\") or not p.is_relative_to(profile):
        raise RuntimeError("Downloads not inside disposable hosted local profile")
    for item in reversed((p, *p.parents)):
        info = item.lstat()
        if info.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT:
            raise RuntimeError("Downloads ancestry is indirect")
    return p


def absent(p):
    # No wildcard, enumeration, opening contents, cleanup, writes or deletion in Downloads.
    try:
        p.lstat()
    except FileNotFoundError:
        return True
    return False


@contextmanager
def attachments():
    fixtures = {k: "NexoraQADeny-" + secrets.token_hex(16) + ".txt" for k in ("Off", "Basic")}
    counts = dict.fromkeys(fixtures, 0)
    lock = Lock()
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass
        def do_GET(self):
            if self.path == "/office":
                payload, kind, disposition = b"<title>Download gate home</title><p>Office fixture</p>", "text/html", None
            elif self.path.startswith("/attachment/") and self.path[12:] in fixtures:
                mode = self.path[12:]
                with lock:
                    counts[mode] += 1
                payload, kind = b"Harmless synthetic plain text. No executable content.\n", "text/plain"
                disposition = f'attachment; filename="{fixtures[mode]}"'
            else:
                self.send_error(404)
                return
            self.send_response(200)
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(len(payload)))
            self.send_header("Cache-Control", "no-store")
            if disposition:
                self.send_header("Content-Disposition", disposition)
            self.end_headers()
            try:
                self.wfile.write(payload)
            except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError):
                pass
    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        t = Thread(target=server.serve_forever, kwargs={"poll_interval": .025}, daemon=True)
        t.start()
        try:
            yield f"http://127.0.0.1:{server.server_port}", fixtures, counts
        finally:
            server.shutdown()
            t.join(3)


def run():
    if os.name != "nt" or os.getenv("GITHUB_ACTIONS") != "true" or os.getenv("RUNNER_ENVIRONMENT") != "github-hosted":
        raise RuntimeError("Requires disposable GitHub-hosted Windows; never run on an owner PC")
    root = known_downloads()
    with exe.open("rb") as stream:
        sha = hashlib.file_digest(stream, "sha256").hexdigest()
    rows, names = [], []
    with attachments() as (origin, files, counts):
        app = Browser()
        try:
            for mode in files:
                app.go(origin + "/office")
                wait(lambda: app.text(100) == "Download gate home", 30)
                ensure_mode(app, mode)
                if "Загрузки файлов отключены" in g.GetWindowText(app.h):
                    raise AssertionError("Stale download notice")
                paths = [root / files[mode], root / (files[mode] + ".crdownload")]
                names.extend(paths)
                assert all(absent(p) for p in paths), "new fixture names already exist"
                app.go(origin + "/attachment/" + mode)
                wait(lambda: counts[mode] == 1 and "Загрузки файлов отключены" in g.GetWindowText(app.h), 25)
                assert all(absent(p) for p in paths), "cancel notice without expected path absence"
                rows.append(dict(mode=mode, server_attachment_gets=counts[mode],
                                 native_cancel_notice=True, exact_final_absent=True, named_partial_absent=True))
        finally:
            app.close()
        if app.p.returncode != 0:
            raise AssertionError("guest shutdown failed")
        # A late write to these named files following shutdown also invalidates the result.
        for _ in range(5):
            if not all(absent(p) for p in names):
                raise AssertionError("unexpected late write to synthetic output")
            time.sleep(.15)
    return dict(exe_sha256=sha, checks=rows, graceful_close=True, checked_after_close=True,
                scope="Only exact generated final and named .crdownload in default KnownFolder; not arbitrary temporary names or all destinations. No permitted Save/provenance/MOTW conclusion.")


if __name__ == "__main__":
    result = run()
    text = json.dumps(result, indent=2)
    Path("qa").mkdir(exist_ok=True)
    Path("qa/download-deny-v05.json").write_text(text, encoding="utf-8")
    print("DOWNLOAD_DENY_V05_SYNTHETIC", text)
