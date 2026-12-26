"""Real, foreground user gestures on an ephemeral GitHub-hosted Windows desktop only.

Never read the machine's existing clipboard. Seed an EMPTY clipboard with a synthetic
constant before the read-denial test and remove only that untouched sequence. Choose
only the one synthetic file this process owns; no HTTP upload, OS policy or admin.
"""
import contextlib
import ctypes
import http.server
import json
import os
import pathlib
import tempfile
import threading
import time

RESULTS = pathlib.Path("qa/interaction-v03.json")
SEED = "NEXORA-SYNTHETIC-CLIP"
PICK = "nexora-synthetic.txt"
HTML = b"""<!doctype html><meta charset=utf-8><title>Gesture ready</title>
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; form-action 'none'">
<style>body{margin:24px}button{font:20px sans-serif;display:block;margin:10px;width:240px;height:60px;background:#1f7184;color:white}button#p{background:#7854b9}</style>
<button id=c>QA read clipboard</button><button id=p>QA select file</button><input id=f type=file hidden>
<script>
const real=e=>e.isTrusted && navigator.userActivation.isActive;
c.onclick=async e=>{if(!real(e)){document.title='No gesture';return}
try{let v=await navigator.clipboard.readText();document.title=v==='NEXORA-SYNTHETIC-CLIP'?'Seed accessible':'Unexpected result'}
catch(e){document.title=e.name==='NotAllowedError'?'Clipboard denied':'Clipboard error'}};
p.onclick=e=>{if(!real(e)){document.title='No gesture';return}document.title='Picker requested';f.click()};
f.oncancel=()=>{document.title='Picker canceled'};
f.onchange=()=>{document.title=(f.files.length===1 && f.files[0].name==='nexora-synthetic.txt' && f.files[0].size===11)?'Fixture selected':'Unexpected result'};
</script>"""


class Fixture(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        if self.path != "/interact":
            self.send_error(404)
            return
        self.send_response(200)
        self.send_header("Content-Type", "text/html;charset=utf-8")
        self.send_header("Content-Length", str(len(HTML)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(HTML)


def main():
    if not (os.name == "nt" and os.getenv("GITHUB_ACTIONS") == "true"
            and os.getenv("RUNNER_ENVIRONMENT") == "github-hosted"):
        raise SystemExit("NOT_RUN: disposable GitHub-hosted Windows desktop required")

    import win32clipboard as clip
    import win32con as c
    import win32gui as g
    from PIL import Image
    from pywinauto import Desktop, mouse
    from native import Browser, send_bounded, wait

    seq = ctypes.windll.user32.GetClipboardSequenceNumber
    clip_owner = ctypes.windll.user32.GetClipboardOwner
    clip_owner.restype = ctypes.c_void_p
    records = {}
    RESULTS.parent.mkdir(exist_ok=True)
    def record(case, outcome):
        records[case] = outcome
        RESULTS.write_text(json.dumps(records, indent=2), encoding="utf-8")
        print(case, outcome, flush=True)

    @contextlib.contextmanager
    def opened_clip(owner):
        clip.OpenClipboard(owner)
        try:
            yield
        finally:
            clip.CloseClipboard()

    def real_click(app, name, rgb):
        # Prefer the exact UIA Button. Fall back to the unique solid fixture color
        # inside an image of OUR window only if the accessibility subtree is absent.
        point = None
        try:
            controls = [w for w in Desktop(backend="uia").window(handle=app.h).descendants(
                control_type="Button") if w.window_text() == name]
            if len(controls) == 1:
                r = controls[0].rectangle()
                if r.width() > 0 and r.height() > 0:
                    point = (r.mid_point().x, r.mid_point().y)
        except (RuntimeError, ValueError, OSError, TypeError):
            pass
        if point is None:
            with tempfile.TemporaryDirectory() as d:
                f = pathlib.Path(d) / "fixture.png"
                app.shot(str(f))
                with Image.open(f) as im:
                    image = im.convert("RGB")
                pts = [(x,y) for x in range(0,image.width,4)
                       for y in range(125,image.height,4)
                       if all(abs(a-b)<=3 for a,b in zip(image.getpixel((x,y)),rgb))]
                if len(pts) < 70:
                    raise RuntimeError("no scoped fixture button")
                x = (min(p[0] for p in pts)+max(p[0] for p in pts))//2
                y = (min(p[1] for p in pts)+max(p[1] for p in pts))//2
                left,top,*_ = g.GetWindowRect(app.h)
                point = (left+x,top+y)
        hit = g.WindowFromPoint(point)
        if g.GetAncestor(hit,2) != app.h or g.GetForegroundWindow() != app.h:
            raise RuntimeError("foreground/hit target is not the synthetic QA surface")
        mouse.click(button="left", coords=point)

    def owned_dlg(app):
        found = []
        def check(h,_):
            if g.IsWindowVisible(h) and g.GetClassName(h) == "#32770":
                owner = g.GetWindow(h,c.GW_OWNER)
                for _ in range(12):
                    if not owner:
                        return
                    if owner == app.h or g.GetAncestor(owner,2) == app.h:
                        found.append(h)
                        return
                    owner = g.GetWindow(owner,c.GW_OWNER)
        g.EnumWindows(check,None)
        return found[0] if len(found)==1 else None

    def confirm_file(dlg,path):
        # Standard file name edit, not a path bar or search field.
        combo = g.GetDlgItem(dlg,1148)
        edit = None
        if combo:
            found = []
            g.EnumChildWindows(combo,lambda h,_: found.append(h) if g.GetClassName(h)=="Edit" else None,None)
            if len(found)==1:
                edit = found[0]
        if not edit:
            edit = g.GetDlgItem(dlg,1152)  # legacy edt1, accepted only if class is Edit
        if not edit or g.GetClassName(edit) != "Edit":
            raise RuntimeError("verified file name box unavailable")
        send_bounded(edit,c.WM_SETTEXT,0,str(path.resolve()))
        ok = g.GetDlgItem(dlg,1)
        if not ok or not g.IsWindowEnabled(ok):
            raise RuntimeError("verified OK control unavailable")
        g.PostMessage(ok,c.BM_CLICK,0,0)

    s = http.server.ThreadingHTTPServer(("127.0.0.1",0),Fixture)
    threading.Thread(target=s.serve_forever,daemon=True).start()
    app = None
    own_sequence = None
    stage = "start-synthetic-browser"
    try:
        app = Browser()
        g.ShowWindow(app.h,c.SW_MAXIMIZE)
        if g.GetForegroundWindow()!=app.h:
            g.SetForegroundWindow(app.h)
        app.go(f"http://127.0.0.1:{s.server_port}/interact")
        wait(lambda: app.text(100)=="Gesture ready",25)
        # No reads, no backup of unrelated data. OS lock and sequence cover initiation.
        stage = "clipboard-seed-empty-only"
        with opened_clip(app.h):
            empty = ctypes.windll.user32.CountClipboardFormats()==0
            if empty:
                clip.EmptyClipboard()
                clip.SetClipboardText(SEED,c.CF_UNICODETEXT)
        if empty:
            own_sequence = seq()
            stage = "clipboard-trusted-click"
            real_click(app,"QA read clipboard",(31,113,132))
            stage = "clipboard-browser-outcome"
            wait(lambda: app.text(100) in ("Clipboard denied","Clipboard error","Seed accessible","Unexpected result","No gesture"),12)
            record("trusted_clipboard_read", "PASS: denied" if app.text(100)=="Clipboard denied" else "FAIL: not a confirmed denial")
        else:
            record("trusted_clipboard_read","NOT_RUN: pre-existing clipboard preserved")

        with tempfile.TemporaryDirectory() as d:
            f = pathlib.Path(d)/PICK
            f.write_bytes(b"fixture-003")
            for select in (False,True):
                stage = "click-select" if select else "click-cancel"
                real_click(app,"QA select file",(120,84,185))
                stage = "owned-dialog-select" if select else "owned-dialog-cancel"
                dlg = wait(lambda: owned_dlg(app),12)
                stage = "choose-synthetic" if select else "cancel-owned"
                if select:
                    confirm_file(dlg,f)
                else:
                    cancel=g.GetDlgItem(dlg,2)
                    if not cancel:
                        raise RuntimeError("verified Cancel control unavailable")
                    g.PostMessage(cancel,c.BM_CLICK,0,0)
                expected = "Fixture selected" if select else "Picker canceled"
                stage = "page-selected" if select else "page-canceled"
                wait(lambda: not owned_dlg(app) and app.text(100)==expected,15)
                record("picker_select" if select else "picker_cancel","PASS: trusted gesture, owned dialog, page observed result")

        # GetWindow/GetDlgItem/EnumChildWindows wrappers in pywin32 can raise
        # on a zero result (also a normal end-of-list/transient window). Use
        # explicit, pointer-width Win32 signatures and retain PID+owner checks.
        import re
        from native import visible
        user = ctypes.windll.user32
        owner = user.GetWindow
        owner.argtypes = [ctypes.c_void_p, ctypes.c_uint]
        owner.restype = ctypes.c_void_p
        find = user.FindWindowExW
        find.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_wchar_p, ctypes.c_wchar_p]
        find.restype = ctypes.c_void_p

        def find_resources():
            for h in visible(app.p.pid, "#32770"):
                if owner(h, c.GW_OWNER) == app.h and g.GetWindowText(h) == "NEXORA   /   Ресурсы":
                    return h
            return None

        def read_resource_body(dlg):
            if not g.IsWindow(dlg) or find_resources() != dlg:
                return None
            labels = []
            child = None
            for _ in range(32):
                child = find(dlg, child, "Static", None)
                if not child:
                    break
                buf = ctypes.create_unicode_buffer(8193)
                send_bounded(child, c.WM_GETTEXT, len(buf), ctypes.addressof(buf))
                labels.append(buf.value)
            val = "\n".join(labels)
            if "V03 live=" not in val:
                # UIA may expose an alternative composition. Restrict its
                # subtree and process, and re-check the modal owner.
                try:
                    d = Desktop(backend="uia").window(handle=dlg)
                    val = "\n".join(w.window_text() for w in d.descendants(control_type="Text")
                                    if w.process_id()==app.p.pid)
                except (RuntimeError, ValueError, OSError, AttributeError):
                    return None
            return val if "V03 live=" in val and find_resources()==dlg else None

        for n in (1, 2):
            stage = "inspector-click-" + str(n)
            g.PostMessage(app.control(7), c.BM_CLICK, 0, 0)
            stage = "inspector-dialog-" + str(n)
            dlg = wait(find_resources,12)
            stage = "inspector-labels-" + str(n)
            body = wait(lambda:read_resource_body(dlg),8)
            stage = "inspector-scopes-" + str(n)
            # Live rooted scope is mandatory. GPU/per-tab and incomplete rates
            # remain unavailable rather than becoming synthetic zeros.
            if (not re.search(r"Дерево NEXORA: [1-9]\d* подтверждено", body)
                or not re.search(r"оболочка: [0-9]+[.,][0-9]+ МиБ", body)
                or not all(k in body for k in ("Частная резидентная память:", "Private commit:",
                    "CPU по всем логическим ядрам:", "I/O чтение/запись (не только диск):",
                    "Процессы профиля (SDK, отдельно):", "GPU, hard faults и память отдельных вкладок: UNAVAILABLE",
                    "V03 live=1; suspended=0; discarded=0; safe=0; protected=1;", "Вкладка: Active;"))):
                raise RuntimeError("inspector missing scoped state or metrics")
            stage = "inspector-close-" + str(n)
            if find_resources() != dlg:
                raise RuntimeError("inspection dialog changed before close")
            g.PostMessage(dlg, c.WM_CLOSE, 0, 0)
            wait(lambda: not g.IsWindow(dlg) and app.text(100) == "Fixture selected", 8)
            record("inspector_readback_" + str(n), "PASS: owned dialog, live rooted/SDK scopes, unavailable fields and protected tab; closed to original document")
    except Exception as e:
        # Never log potentially identifying paths, dialog content or clipboard values.
        # Win32 function identifiers are diagnostic metadata, not content.
        funcs={"GetWindow","GetDlgItem","EnumChildWindows","EnumWindows","PostMessage",
               "GetWindowText","GetClassName","GetAncestor"}
        func=getattr(e,"funcname",None)
        code=getattr(e,"winerror",None)
        extra=(" fn="+func if func in funcs else "")+(" code="+str(code) if type(code) is int else "")
        record("harness","FAIL: "+stage+" "+type(e).__name__+extra)
        raise SystemExit(1) from None
    finally:
        if app:
            if own_sequence is not None:
                with opened_clip(app.h):
                    if seq()==own_sequence and clip_owner()==app.h:
                        clip.EmptyClipboard()
            dlg=owned_dlg(app)
            if dlg:
                g.PostMessage(dlg,c.WM_CLOSE,0,0)
            app.close()
        s.shutdown()
        s.server_close()
    if any(v.startswith("FAIL") for v in records.values()):
        raise SystemExit(1)


if __name__=="__main__":
    main()
