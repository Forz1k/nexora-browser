"""Exact synthetic local Studio ModeProfile import into owned Browser Settings.
No network navigation, global input, owner profile or public screenshot."""
import ctypes
import hashlib
import json
import os
import pathlib
import shutil
import stat
import sys
import tempfile
import time
from unittest.mock import patch

def run(export_v51=False):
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
    assert json.loads(hostile.read_bytes()).get("command")=="ignored"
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
    shell=None;results=[];export_results=[];phase="start";primary=None
    # Raw GetDlgCtrlID/GetParent/GetWindow safely return 0 for absent controls.
    # pywin32 GetDlgItem can raise when an outer Explorer dialog does not have
    # the legacy direct edt1 control (modern common dialogs nest the edit).
    user32=ctypes.windll.user32
    hwnd_t=ctypes.c_void_p
    get_id=user32.GetDlgCtrlID;get_id.argtypes=[hwnd_t];get_id.restype=ctypes.c_int
    get_parent=user32.GetParent;get_parent.argtypes=[hwnd_t];get_parent.restype=hwnd_t
    get_owner=user32.GetWindow;get_owner.argtypes=[hwnd_t,ctypes.c_uint];get_owner.restype=hwnd_t
    def mark(name):
        nonlocal phase
        phase=name;print("MODE_IMPORT_PHASE "+name,flush=True)
    def record(name,ok):
        if not ok: raise AssertionError(name)
        results.append(name);print("MODE_IMPORT_PASS "+name,flush=True)
    def export_record(name,ok):
        if not ok: raise AssertionError(name)
        export_results.append(name);print("MODE_EXPORT_PASS "+name,flush=True)
    def launch():
        with patch.dict(os.environ,{"LOCALAPPDATA":str(local)}):
            return Browser("--profile=Work")
    def owned(hwnd):
        return bool(shell is not None and shell.p.poll() is None and hwnd and g.IsWindow(hwnd) and
                    wp.GetWindowThreadProcessId(hwnd)[1]==shell.p.pid)
    def owned_modal(hwnd):
        if not owned(hwnd) or g.GetClassName(hwnd)!="#32770":return False
        # All modal operations require the original live process AND a
        # GW_OWNER chain leading to its exact test shell, including nested
        # common-dialog validation boxes. Never inspect a foreign dialog.
        owner=get_owner(hwnd,4);seen={hwnd}
        while owner and owner not in seen and owned(owner):
            if owner==shell.h:return True
            seen.add(owner);owner=get_owner(owner,4)
        return False
    def modals():
        if shell is None or shell.p.poll() is not None:return []
        return [h for h in visible(shell.p.pid,"#32770") if owned_modal(h)]
    chooser_title="Выбрать локальный профиль оформления NEXORA"
    preview_title="Импорт оформления NEXORA"
    save_title="Сохранить новый профиль для NEXORA"
    export_preview_title="Экспорт оформления в NEXORA"
    def dialog(title):
        def unique():
            found=[h for h in modals() if g.GetWindowText(h)==title]
            return found[0] if len(found)==1 else None
        return wait(unique,10)
    def descendants(hwnd):
        if not owned(hwnd):return []
        children=[]
        g.EnumChildWindows(hwnd,lambda child,_:children.append(child) or True,None)
        return [h for h in children if owned(h)]
    def is_active_control(hwnd):
        return owned(hwnd) and g.IsWindowVisible(hwnd) and g.IsWindowEnabled(hwnd)
    def child_by_id(hwnd,ident,cls):
        matches=[h for h in descendants(hwnd) if get_id(h)==ident and g.GetClassName(h).casefold()==cls.casefold() and is_active_control(h)]
        return matches[0] if len(matches)==1 else None
    def post_click(hwnd):
        if not is_active_control(hwnd) or g.GetClassName(hwnd).casefold()!="button":
            raise AssertionError("exact owned enabled button not available")
        g.PostMessage(hwnd,c.BM_CLICK,0,0)
    def wait_closed(hwnd,title):
        # Hidden is not sufficient. A recycled HWND with a different title
        # also proves the original modal ended, not merely lost visibility.
        wait(lambda:not owned(hwnd) or g.GetWindowText(hwnd)!=title,10)
    def read_text(hwnd):
        if not owned(hwnd):raise AssertionError("foreign text control")
        # GetWindowText does NOT retrieve another process's child control
        # text reliably, even for static text. Explicit bounded WM_GETTEXT.
        buffer=ctypes.create_unicode_buffer(8193)
        length=send_bounded(hwnd,c.WM_GETTEXT,len(buffer),ctypes.addressof(buffer))
        if length>=len(buffer)-1:raise AssertionError("owned control text exceeded fixture bound")
        return buffer.value
    def safe_diagnostics():
        # No captions, path values, control text, profile names or contents.
        result=[]
        for h in modals():
            title=g.GetWindowText(h)
            kind={chooser_title:"chooser",preview_title:"preview",save_title:"export-chooser",export_preview_title:"export-preview"}.get(title,"other-owned-modal")
            nodes=[]
            for child in descendants(h)[:128]:
                cls=g.GetClassName(child)
                if cls in {"Edit","ComboBox","ComboBoxEx32","Button","#32770"}:
                    parent=get_parent(child)
                    nodes.append({"class":cls,"id":get_id(child),"parentId":get_id(parent) if parent and owned(parent) else None,
                                  "visible":bool(g.IsWindowVisible(child)),"enabled":bool(g.IsWindowEnabled(child))})
            result.append({"kind":kind,"controls":nodes})
        print("MODE_IMPORT_DIAGNOSTICS="+json.dumps({"phase":phase,"modals":result},ensure_ascii=True),flush=True)
    def open_settings():
        g.PostMessage(shell.h,c.WM_COMMAND,44,0)
        return wait(lambda:owned(shell.control(346)) and g.IsWindowVisible(shell.control(346)) and
                    "Импорт профиля NEXORA" in shell.text(346),10)
    def filename_control(pick,exporting=False):
        # The actual hosted Explorer Save dialog has a visible Edit id1001
        # under a visible ComboBox id0, unlike Open's legacy 1148/1152 route.
        # Restrict that alternative to this exact owned titled Save dialog
        # and verify the application's fixed initial filename (Explorer may
        # display it with the selected JSON extension suppressed). Never pick
        # a generic/hidden search or address Edit, or an arbitrary combo.
        if exporting:
            if not owned_modal(pick) or g.GetWindowText(pick)!=save_title:return None
            candidates=[]
            for field in descendants(pick):
                if get_id(field)!=1001 or g.GetClassName(field).casefold()!="edit" or not is_active_control(field):continue
                combo=get_parent(field)
                if not is_active_control(combo) or get_id(combo)!=0 or g.GetClassName(combo).casefold()!="combobox":continue
                candidates.append(field)
            if len(candidates)!=1:return None
            field=candidates[0]
            return field if read_text(field) in {"nexora-browser-appearance.json","nexora-browser-appearance"} else None
        # Identify ONLY the standard Explorer Open file-name subtree or
        # legacy edt1, not the unrelated Search/Address edit. IDs from dlgs.h.
        def is_filename(edit):
            current=edit;seen=set()
            while current and current!=pick and current not in seen and owned(current):
                ident=get_id(current);cls=g.GetClassName(current).casefold()
                if (current==edit and ident==1152) or (ident==1148 and cls in {"comboboxex32","combobox","edit"}):
                    return True
                seen.add(current);current=get_parent(current)
            return False
        candidates=[h for h in descendants(pick) if g.GetClassName(h).casefold()=="edit" and is_active_control(h) and is_filename(h)]
        return candidates[0] if len(candidates)==1 else None
    def pick_file(path=None,label="cancel",exporting=False):
        title=save_title if exporting else chooser_title
        mark(label+":open-chooser")
        post_click(shell.control(347 if exporting else 346))
        pick=dialog(title)
        if path is None:
            mark(label+":actual-cancel")
            post_click(wait(lambda:child_by_id(pick,2,"Button"),5));wait_closed(pick,title);return
        mark(label+":locate-filename")
        field=wait(lambda:filename_control(pick,exporting),5)
        if exporting:print("MODE_EXPORT_FILENAME_DEFAULT_MATCH=true",flush=True)
        # Report only the bounded field class/ID, never typed file path.
        print("MODE_IMPORT_FILENAME_CONTROL="+json.dumps({"id":get_id(field),"class":"Edit"}),flush=True)
        expected=str(path.resolve())
        mark(label+":set-filename")
        if not send_bounded(field,c.WM_SETTEXT,0,expected):raise AssertionError("owned filename control rejected text")
        if read_text(field)!=expected:raise AssertionError("owned filename readback mismatch")
        # The modern Save filename ComboBox can display WM_SETTEXT yet
        # retain its prior selected item unless notified of real edit changes.
        # Clear and insert via native edit operations (not global input) and
        # verify both the same edit and its exact owned ComboBox text. Open's
        # proven legacy path and enabled actual button policy remain intact.
        if exporting:
            combo=get_parent(field)
            if not is_active_control(combo) or get_id(combo)!=0 or g.GetClassName(combo).casefold()!="combobox":
                raise AssertionError("owned Save filename combo changed")
            send_bounded(field,c.EM_SETSEL,0,-1)
            send_bounded(field,c.EM_REPLACESEL,0,"")
            if read_text(field)!="":raise AssertionError("Save edit clear notification failed")
            send_bounded(field,c.EM_REPLACESEL,0,expected)
            if read_text(field)!=expected or read_text(combo)!=expected:
                raise AssertionError("Save edit/combo filename readback mismatch")
            print("MODE_EXPORT_FILENAME_COMBO_VERIFIED=true",flush=True)
        elif not child_by_id(pick,1,"Button"):
            send_bounded(field,c.EM_SETSEL,0,-1)
            send_bounded(field,c.EM_REPLACESEL,0,expected)
            if read_text(field)!=expected:raise AssertionError("filename edit notification readback mismatch")
        print("MODE_IMPORT_FILENAME_VERIFIED=true",flush=True)
        mark(label+":actual-open")
        post_click(wait(lambda:child_by_id(pick,1,"Button"),5))
        wait_closed(pick,title)
        mark(label+":chooser-closed")
    def read_preview():
        mark("actual-preview")
        preview=dialog(preview_title)
        texts="\n".join(read_text(h) for h in descendants(preview) if g.GetClassName(h).casefold()=="static")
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
            ids=range(340,348 if export_v51 else 347)
            if not all(owned(shell.control(i)) and g.IsWindowVisible(shell.control(i)) for i in ids):return False
            client=g.GetClientRect(shell.h)
            boxes=[]
            for i in ids:
                l,t,r,b=g.GetWindowRect(shell.control(i))
                x,y=g.ScreenToClient(shell.h,(l,t));right,bottom=g.ScreenToClient(shell.h,(r,b))
                if not (0<=x<right<=client[2] and 0<=y<bottom<=client[3]):return False
                boxes.append((x,y,right,bottom))
            return all(not(min(a[2],b[2])>max(a[0],b[0]) and min(a[3],b[3])>max(a[1],b[1])) for i,a in enumerate(boxes) for b in boxes[:i])
        record("all eight appearance controls fit small owned window" if export_v51 else "all seven appearance controls fit small owned window",wait(fits,8))
        g.MoveWindow(shell.h,0,0,1120,715,True)
        pick_file()
        wait(lambda:"Импорт отменён" in g.GetWindowText(shell.h))
        record("file chooser cancellation preserves bytes",current.read_bytes()==before)
        pick_file(hostile,"hostile")
        mark("hostile:rejection")
        wait(lambda:"Файл не принят" in g.GetWindowText(shell.h))
        record("hostile schema rejected without preview",not any(g.GetWindowText(h)=="Импорт оформления NEXORA" for h in visible(shell.p.pid,"#32770")) and current.read_bytes()==before)
        pick_file(selected,"valid-decline");preview=read_preview()
        try:
            with selected.open("r+b"):pass
        except PermissionError:
            record("preview holds exact source read-only pin",selected.read_bytes()==fixture)
        else:
            raise AssertionError("source unexpectedly writable during confirmation")
        mark("valid-decline:actual-cancel")
        post_click(wait(lambda:child_by_id(preview,2,"Button"),5));wait_closed(preview,preview_title)
        wait(lambda:"Импорт отменён" in g.GetWindowText(shell.h))
        record("declined appearance leaves prefs unchanged",current.read_bytes()==before and "тёмная" in shell.text(340) and "3 из 6" in shell.text(342))
        pick_file(selected,"valid-apply");preview=read_preview()
        mark("valid-apply:actual-confirm")
        post_click(wait(lambda:child_by_id(preview,1,"Button"),5));wait_closed(preview,preview_title)
        mark("valid-apply:await-durable-save")
        wait(lambda:"светлая" in shell.text(340) and "1 из 6" in shell.text(342) and "включено" in shell.text(343),10)
        wait(lambda:"Профиль оформления NEXORA сохранён" in g.GetWindowText(shell.h),12)
        expected=json.loads(before)
        expected["appearance"].update(theme=1,accent=0,reduced_motion=True)
        expected["light"]=True
        record("confirmed existing writer stored only appearance",json.loads(current.read_bytes())==expected)
        record("source bytes and no runtime children unchanged",selected.read_bytes()==fixture and not psutil.Process(shell.p.pid).children(recursive=True))
        if export_v51:
            # This exact appearance came from the confirmed V48 import above.
            # Export must not mutate ANY Browser state or source, and must
            # not expose the named profile or private synthetic tab history.
            browser_fixture=pathlib.Path("crates/browser-core/tests/fixtures/nexora-browser-mode-export-v51.json").read_bytes()
            browser_fixture_hash=hashlib.sha256(browser_fixture).hexdigest()
            assert browser_fixture_hash=="04c4f16721820861ed0477bbf0cba923e68d12136b6d1da09657a5d669859b74"
            stored=current.read_bytes()
            def exact_state():
                return current.read_bytes()==stored and selected.read_bytes()==fixture and json.loads(stored)==expected and not psutil.Process(shell.p.pid).children(recursive=True)
            def no_stage():
                return not any(p.name.startswith(".nexora-mode-") for p in root.iterdir())
            def export_status():
                if not owned(shell.h):return "unavailable"
                title=g.GetWindowText(shell.h)
                # Fixed coarse codes only. No raw captions, paths, profile
                # names or file contents. A prior status can be visible until
                # the modal's new result is rendered; do not treat it as PASS.
                for fragment,code in [
                    ("Новый профиль оформления для NEXORA сохранён","published"),
                    ("Файл уже существует. Выбери новое имя; существующий файл не изменён","collision"),
                    ("Экспорт в NEXORA не выполнен. Новый профиль не создан","failed"),
                    ("Экспорт не подтверждён: возможно, остался временный файл","cleanup-unconfirmed"),
                    ("Публикация профиля не подтверждена","publication-unconfirmed"),
                    ("Экспорт в NEXORA отменён. Файл не создан","cancelled"),
                    ("Выбери обычный локальный каталог NTFS","path-denied"),
                    ("Путь экспорта не принят","path-denied"),
                    ("Не удалось сохранить сессию","session-write-error"),
                ]:
                    if fragment in title:return code
                return "other"
            def file_matches(path,data):
                try:
                    with path.open("rb") as exact:return exact.read(len(data)+1)==data
                except OSError:return False
            def wait_export_result(wanted,target,expected_bytes,expected_entries):
                observations=[]
                def observed():
                    code=export_status()
                    if not observations or observations[-1]!=code:
                        if len(observations)<16:observations.append(code)
                    return code==wanted
                try:
                    wait(observed,12)
                finally:
                    # Only known synthetic fixture booleans, no names/paths,
                    # bounded reads of the requested target and source files.
                    try:
                        result={"wanted":wanted,"observed":observations,"terminal":export_status(),
                            "requestedExists":target.exists(),"requestedExactExpected":file_matches(target,expected_bytes),
                            "requestedExactExport":file_matches(target,browser_fixture),
                            "doubledExtensionExists":target.with_name(target.name+".json").exists(),
                            "defaultNameExists":(root/"nexora-browser-appearance.json").exists(),
                            "unexpectedRootEntries":min(128,len({p.name for p in root.iterdir()}-expected_entries)),
                            "stageAbsent":no_stage(),"sourceUnchanged":file_matches(selected,fixture),
                            "profileUnchanged":file_matches(current,stored),"ownedModals":len(modals())}
                        print("MODE_EXPORT_RESULT_DIAGNOSTICS="+json.dumps(result,ensure_ascii=True),flush=True)
                    except Exception as diagnostic_error:
                        print("MODE_EXPORT_RESULT_DIAGNOSTICS_ERROR="+type(diagnostic_error).__name__,flush=True)
            def export_preview():
                mark("export:actual-preview")
                preview=dialog(export_preview_title)
                texts="\n".join(read_text(h) for h in descendants(preview) if g.GetClassName(h).casefold()=="static")
                export_record("actual export preview only",all(t in texts for t in ["NEXORA Browser","светлая","меньше движения","#818CF8","#4F46C9","Существующий файл не заменяется"]) and
                    "Work" not in texts and str(root) not in texts and "synthetic.invalid" not in texts and "Синтетический V47" not in texts)
                default=send_bounded(preview,0x400,0,0)
                export_record("export default cancel",(default&0xFFFF)==2 and ((default>>16)&0xFFFF)==0x534B)
                return preview
            entries={p.name for p in root.iterdir()}
            pick_file(label="export-picker-cancel",exporting=True)
            wait(lambda:"Экспорт в NEXORA отменён" in g.GetWindowText(shell.h))
            export_record("export chooser cancellation creates no file",{p.name for p in root.iterdir()}==entries and exact_state() and no_stage())
            declined=root/"declined-browser-mode.json"
            pick_file(declined,"export-confirm-decline",exporting=True);preview=export_preview()
            export_record("new target absent before explicit confirmation",not declined.exists() and no_stage())
            mark("export:actual-decline")
            post_click(wait(lambda:child_by_id(preview,2,"Button"),5));wait_closed(preview,export_preview_title)
            wait(lambda:"Экспорт в NEXORA отменён" in g.GetWindowText(shell.h))
            export_record("declined export leaves target absent and prefs unchanged",not declined.exists() and {p.name for p in root.iterdir()}==entries and exact_state() and no_stage())
            collision=root/"existing-browser-mode.json";collision.write_bytes(b"existing synthetic file")
            pick_file(collision,"export-collision",exporting=True);preview=export_preview()
            mark("export:actual-collision-confirm")
            post_click(wait(lambda:child_by_id(preview,1,"Button"),5));wait_closed(preview,export_preview_title)
            wait_export_result("collision",collision,b"existing synthetic file",entries|{collision.name})
            export_record("explicit collision refuses overwrite and cleans stage",collision.read_bytes()==b"existing synthetic file" and exact_state() and no_stage() and {p.name for p in root.iterdir()}==(entries|{collision.name}))
            output=root/"new-browser-mode.json"
            pick_file(output,"export-create",exporting=True);preview=export_preview()
            export_record("new output absent and session unchanged before confirm",not output.exists() and exact_state() and no_stage())
            mark("export:actual-create-confirm")
            post_click(wait(lambda:child_by_id(preview,1,"Button"),5));wait_closed(preview,export_preview_title)
            wait_export_result("published",output,browser_fixture,entries|{collision.name,output.name})
            export_record("actual exported file identical to Rust fixture",output.read_bytes()==browser_fixture)
            export_record("export preserves complete Browser profile/source and cleans stage",exact_state() and collision.read_bytes()==b"existing synthetic file" and no_stage() and not declined.exists() and {p.name for p in root.iterdir()}==(entries|{collision.name,output.name}))
        frame=root/"synthetic-settings.png";shell.shot(frame)
        frame_sha=hashlib.sha256(frame.read_bytes()).hexdigest()
        mark("first-graceful-close")
        shell.close();record("first exact process graceful exit",shell.p.returncode==0);shell=None
        mark("reopen")
        shell=launch();open_settings()
        record("profile reopen restores actual theme and motion", "светлая" in shell.text(340) and "1 из 6" in shell.text(342) and "включено" in shell.text(343) and json.loads(current.read_bytes())==expected)
        record("reopen no engine",not psutil.Process(shell.p.pid).children(recursive=True))
        mark("reopen-graceful-close")
        shell.close();record("reopen graceful exit",shell.p.returncode==0);shell=None
        receipt={"source":os.getenv("GITHUB_SHA"),"fixtureSha256":fixture_hash,"frameSha256":frame_sha,"physical":False,
                 "checks":results,"count":len(results),"tabStateUnchanged":True,"noEngine":True,"sourceUnchanged":True}
        if export_v51:
            receipt.update({"exportChecks":export_results,"exportCount":len(export_results),"exportFixtureSha256":browser_fixture_hash,
                            "exportExact":True,"exportNoOverwrite":True,"exportStateUnchanged":True})
    except BaseException as error:
        primary=error
        print("MODE_IMPORT_PRIMARY_FAILURE="+json.dumps({"phase":phase,"type":type(error).__name__}),flush=True)
        try:safe_diagnostics()
        except Exception as diagnostic_error:
            print("MODE_IMPORT_DIAGNOSTICS_ERROR="+type(diagnostic_error).__name__,flush=True)
        raise
    finally:
        cleanup_errors=[]
        if shell is not None:
            # Cancel/dismiss only exact owned #32770s. Never accept a
            # modal or post global input to get the test through a failure.
            if shell.p.poll() is None:
                try:
                    deadline=time.monotonic()+3
                    while time.monotonic()<deadline and (dialogs:=modals()):
                        # Most nested/latest modal first. WM_CLOSE never
                        # approves the import; the application defaults cancel.
                        for h in reversed(dialogs):
                            if owned_modal(h):g.PostMessage(h,c.WM_CLOSE,0,0)
                        time.sleep(.15)
                    shell.close()
                    if shell.p.returncode!=0:raise RuntimeError("owned cleanup exit code was not zero")
                    print("MODE_IMPORT_CLEANUP_GRACEFUL=true",flush=True)
                except BaseException as cleanup_error:
                    cleanup_errors.append(cleanup_error)
                    # Browser.close may already have killed its exact held
                    # process. Never report a forced exit as a successful QA.
                    if shell.p.poll() is None:
                        try:shell.p.kill();shell.p.wait(timeout=5)
                        except BaseException as kill_error:cleanup_errors.append(kill_error)
                    print("MODE_IMPORT_CLEANUP_GRACEFUL=false",flush=True)
            if shell.p.poll() is None:cleanup_errors.append(RuntimeError("exact owned process remains"))
        try:
            # One exact fresh test root only; do not follow a redirected
            # fixture, or erase data while the test process remains live.
            if shell is not None and shell.p.poll() is None:raise AssertionError("live owned process prevents scratch cleanup")
            if os.lstat(root).st_file_attributes&stat.FILE_ATTRIBUTE_REPARSE_POINT:raise AssertionError("redirected QA root")
            for parent,dirs,files in os.walk(root,followlinks=False):
                for name in dirs+files:
                    info=os.lstat(pathlib.Path(parent)/name)
                    if info.st_file_attributes&stat.FILE_ATTRIBUTE_REPARSE_POINT:raise AssertionError("redirected QA scratch")
            shutil.rmtree(root)
            if root.exists():raise AssertionError("owned scratch remains")
            print("MODE_IMPORT_OWNED_SCRATCH_REMOVED=true",flush=True)
        except BaseException as cleanup_error:
            cleanup_errors.append(cleanup_error)
            print("MODE_IMPORT_OWNED_SCRATCH_REMOVED=false",flush=True)
        for cleanup_error in cleanup_errors:
            print("MODE_IMPORT_CLEANUP_ERROR="+type(cleanup_error).__name__,flush=True)
        if cleanup_errors and primary is None:raise RuntimeError("owned cleanup failed") from cleanup_errors[0]
    receipt["ownedScratchRemoved"]=True
    print("NEXORA_MODE_HANDOFF_RESULT="+json.dumps(receipt,ensure_ascii=True),flush=True)

if __name__=="__main__":
    if len(sys.argv)>2 or len(sys.argv)==2 and sys.argv[1]!="--export-v51":raise SystemExit("Unsupported test argument")
    run(export_v51=len(sys.argv)==2)
