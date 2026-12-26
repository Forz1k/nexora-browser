"""Read only this exact QA shell's own native Resource Center, not foreground text."""
import ctypes
from contextlib import contextmanager
import win32process as wp
from native import c, g, send_bounded, wait

_get = ctypes.windll.user32.GetDlgItem
_get.argtypes = [ctypes.c_void_p, ctypes.c_int]
_get.restype = ctypes.c_void_p

def inline(app):
    h = _get(app.h, 62)
    return h if (h and wp.GetWindowThreadProcessId(h)[1] == app.p.pid
                 and g.GetAncestor(h, 2) == app.h and g.GetClassName(h).lower() == "edit") else None

@contextmanager
def inspector(app, *, opened=False):
    if not opened:
        opener = app.control(7)
        if not g.IsWindowVisible(opener):
            from menu_v04 import choose
            choose(app, "Центр ресурсов")
        else:
            g.PostMessage(opener, c.BM_CLICK, 0, 0)
    # V0.5 hides diagnostics by default; exercise the visible disclosure,
    # never read a hidden edit as evidence of the UI or bypass the gate.
    expand = _get(app.h, 370)
    if expand and wp.GetWindowThreadProcessId(expand)[1] == app.p.pid:
        wait(lambda: g.IsWindowVisible(expand), 8)
        if not g.IsWindowVisible(inline(app)):
            send_bounded(expand, c.BM_CLICK)
    def ready():
        h = inline(app)
        if h and g.IsWindowVisible(h):
            text = app.text(62)
            if "V03 live=" in text:
                return text
        return None
    try:
        yield wait(ready, 15)
    finally:
        h = inline(app)
        if h and g.IsWindowVisible(h):
            send_bounded(app.h, c.WM_COMMAND, 63)
            wait(lambda: not inline(app) or not g.IsWindowVisible(inline(app)), 8)
