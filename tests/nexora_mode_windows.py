"""Exact synthetic local Studio ModeProfile import into owned Browser Settings.
No network navigation, global input, owner profile or public screenshot."""
import hashlib
import json
import os
import pathlib
import shutil
import stat
import tempfile
import time
from unittest.mock import patch

def run():
    if os.name!="nt" or os.getenv("GITHUB_ACTIONS")!="true" or os.getenv("RUNNER_ENVIRONMENT")!="github-hosted":
        raise SystemExit("NOT_RUN: disposable hosted Windows only")
    from native import Browser,c,g,wp,wait,visible,send_bounded
    import psutil
    fixture=pathlib.Path("crates/browser-core/tests/fixtures/nexora-mode-export-v47.json").read_bytes()
    fixture_hash=hashlib.sha256(fixture).hexdigest()
    assert fixture_hash=="93a1f91581645af28a1f7c011809ffa7e59c3e616d0d39556d9405469f823346"
    root=pathlib.Path(tempfile.mkdtemp(prefix="NexoraAppearanceV48-",dir=str(pathlib.Path(tempfile.gettempdir()).resolve()))).resolve()
    selected=root/"mode.json";selected.write_bytes(fixture)
    hostile=root/"invalid.json";hostile.write_bytes(fixture.replace(b'"schema": 1',b'"schema": 1, "command": "ignored"'))
    local=root/"Local profile"
    current=local/"NexoraBrowser"/"Work"/"session.json"
    current.parent.mkdir(parents=True,exist_ok=False)
    initial={"version":4,"shield_enabled":True,"tabs":[{"kind":"home"}],"office":True,"active":0,"pinned":[True],
        "history":["https://synthetic.invalid/history"],"bookmarks":["https://synthetic.invalid/bookmark"],"search":2,
        "light":False,"custom":True,"warm":2,"appearance":{"startup_list":False,"layout":2,"width":264,"density":1,
        "accent":2,"reduced_motion":False,"theme":0}}
    # Match the exact existing tagged Home schema; no actual site is created.
    before=json.dumps(initial,ensure_ascii=True,separators=(",",":")).encode()
    current.write_bytes(before)
    shell=None;results=[]
    def record(name,ok):
        if not ok: raise AssertionError(name)
        results.append(name);print("MODE_IMPORT_PASS "+name,flush=True)
    def launch():
        with patch.dict(os.environ,{"LOCALAPPDATA":str(local)}):
            return Browser("--profile=Work")
    def owned(hwnd):
        return bool(hwnd and g.IsWindow(hwnd) and wp.GetWindowThreadProcessId(hwnd)[1]==shell.p.pid)
    def dialog(title):
        return wait(lambda:next((h for h in visible(shell.p.pid,"#32770") if g.GetWindowText(h)==title and owned(h)),None),10)
    def descendants(hwnd):
        children=[]
        g.EnumChildWindows(hwnd,lambda child,_:children.append(child) or True,None)
        return [h for h in children if owned(h)]
    def post_click(hwnd):
        if not owned(hwnd):raise AssertionError("foreign control")
        g.PostMessage(hwnd,c.BM_CLICK,0,0)
    def wait_closed(hwnd):
        wait(lambda:not g.IsWindow(hwnd) or not g.IsWindowVisible(hwnd),10)
    def open_settings():
        g.PostMessage(shell.h,c.WM_COMMAND,44,0)
        return wait(lambda:owned(shell.control(346)) and g.IsWindowVisible(shell.control(346)) and
                    "Импорт профиля NEXORA" in shell.text(346),10)
    def pick_file(path=None):
        post_click(shell.control(346))
        pick=dialog("Выбрать локальный профиль оформления NEXORA")
        if path is None:
            post_click(g.GetDlgItem(pick,2));wait_closed(pick);return
        # The Explorer common dialog's documented file-name combo (cmb13)
        # or edt1. Never select an unrelated Edit/search field, never type to
        # a global foreground or another process.
        combo=g.GetDlgItem(pick,1148)
        edit=g.GetDlgItem(pick,1152)
        candidates=[]
        if owned(edit) and g.IsWindowVisible(edit) and g.IsWindowEnabled(edit) and g.GetClassName(edit)=="Edit":candidates.append(edit)
        if owned(combo) and g.IsWindowVisible(combo):
            if g.GetClassName(combo)=="Edit":candidates.append(combo)
            else:candidates.extend(h for h in descendants(combo) if g.GetClassName(h)=="Edit" and g.IsWindowVisible(h) and g.IsWindowEnabled(h))
        candidates=list(dict.fromkeys(candidates))
        if len(candidates)!=1:
            raise AssertionError("exact owned common-dialog filename field unavailable")
        send_bounded(candidates[0],c.WM_SETTEXT,0,str(path.resolve()))
        ok=g.GetDlgItem(pick,1)
        if not owned(ok):raise AssertionError("common dialog Open unavailable")
        post_click(ok);wait_closed(pick)
    def read_preview():
        preview=dialog("Импорт оформления NEXORA")
        texts="\n".join(g.GetWindowText(h) for h in descendants(preview) if g.GetClassName(h)=="Static")
        record("actual typed preview only",all(t in texts for t in ["тёмная","светлая","меньше движения","#9D87FF","#818CF8","#4F46C9","не точное совпадение"]) and
               "Синтетический V47" not in texts and str(root) not in texts and "synthetic.invalid" not in texts)
        # DM_GETDEFID high word DC_HASDEFID and id 2: safe default Cancel.
        default=send_bounded(preview,0x400,0,0)
        record("default cancel",(default&0xFFFF)==2 and ((default>>16)&0xFFFF)==0x534B)
        return preview
    try:
        shell=launch()
        open_settings()
        record("native window no WebView child",not psutil.Process(shell.p.pid).children(recursive=True))
        # Verify the actual new seventh native control fits bounded native min
        # layout; no global mouse/keyboard injection required.
        g.MoveWindow(shell.h,0,0,800,500,True)
        def fits():
            ids=range(340,347)
            if not all(owned(shell.control(i)) and g.IsWindowVisible(shell.control(i)) for i in ids):return False
            client=g.GetClientRect(shell.h)
            boxes=[]
            for i in ids:
                l,t,r,b=g.GetWindowRect(shell.control(i))
                x,y=g.ScreenToClient(shell.h,(l,t));right,bottom=g.ScreenToClient(shell.h,(r,b))
                if not (0<=x<right<=client[2] and 0<=y<bottom<=client[3]):return False
                boxes.append((x,y,right,bottom))
            return all(not(min(a[2],b[2])>max(a[0],b[0]) and min(a[3],b[3])>max(a[1],b[1])) for i,a in enumerate(boxes) for b in boxes[:i])
        record("all seven appearance controls fit small owned window",wait(fits,8))
        g.MoveWindow(shell.h,0,0,1120,715,True)
        pick_file()
        wait(lambda:"Импорт отменён" in g.GetWindowText(shell.h))
        record("file chooser cancellation preserves bytes",current.read_bytes()==before)
        pick_file(hostile)
        wait(lambda:"Файл не принят" in g.GetWindowText(shell.h))
        record("hostile schema rejected without preview",not any(g.GetWindowText(h)=="Импорт оформления NEXORA" for h in visible(shell.p.pid,"#32770")) and current.read_bytes()==before)
        pick_file(selected);preview=read_preview()
        try:
            with selected.open("r+b"):pass
        except OSError:
            record("preview holds exact source read-only pin",True)
        else:
            raise AssertionError("source unexpectedly writable during confirmation")
        post_click(g.GetDlgItem(preview,2));wait_closed(preview)
        wait(lambda:"Импорт отменён" in g.GetWindowText(shell.h))
        record("declined appearance leaves prefs unchanged",current.read_bytes()==before and "тёмная" in shell.text(340) and "3 из 6" in shell.text(342))
        pick_file(selected);preview=read_preview()
        post_click(g.GetDlgItem(preview,1));wait_closed(preview)
        wait(lambda:"светлая" in shell.text(340) and "1 из 6" in shell.text(342) and "включено" in shell.text(343),10)
        wait(lambda:"Профиль оформления NEXORA сохранён" in g.GetWindowText(shell.h),12)
        expected=json.loads(before)
        expected["appearance"].update(theme=1,accent=0,reduced_motion=True)
        expected["light"]=True
        record("confirmed existing writer stored only appearance",json.loads(current.read_bytes())==expected)
        record("source bytes and no runtime children unchanged",selected.read_bytes()==fixture and not psutil.Process(shell.p.pid).children(recursive=True))
        frame=root/"synthetic-settings.png";shell.shot(frame)
        frame_sha=hashlib.sha256(frame.read_bytes()).hexdigest()
        shell.close();record("first exact process graceful exit",shell.p.returncode==0);shell=None
        shell=launch();open_settings()
        record("profile reopen restores actual theme and motion", "светлая" in shell.text(340) and "1 из 6" in shell.text(342) and "включено" in shell.text(343) and json.loads(current.read_bytes())==expected)
        record("reopen no engine",not psutil.Process(shell.p.pid).children(recursive=True))
        shell.close();record("reopen graceful exit",shell.p.returncode==0);shell=None
        receipt={"source":os.getenv("GITHUB_SHA"),"fixtureSha256":fixture_hash,"frameSha256":frame_sha,"physical":False,
                 "checks":results,"count":len(results),"tabStateUnchanged":True,"noEngine":True,"sourceUnchanged":True}
    finally:
        if shell is not None and shell.p.poll() is None:shell.close()
        # One exact fresh test root only; do not follow a redirected fixture.
        for parent,dirs,files in os.walk(root,followlinks=False):
            for name in dirs+files:
                info=os.lstat(pathlib.Path(parent)/name)
                if info.st_file_attributes&stat.FILE_ATTRIBUTE_REPARSE_POINT:raise AssertionError("redirected QA scratch")
        shutil.rmtree(root)
        if root.exists():raise AssertionError("owned scratch remains")
    receipt["ownedScratchRemoved"]=True
    print("NEXORA_MODE_HANDOFF_RESULT="+json.dumps(receipt,ensure_ascii=True),flush=True)

if __name__=="__main__":
    run()
