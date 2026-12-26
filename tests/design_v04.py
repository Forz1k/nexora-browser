"""Private-surface, synthetic-only Windows GUI acceptance. Never capture the desktop.

Export exactly the fixed list below plus its safe manifest; these are not videos,
profiles, an installer, credentials, or screenshots of the owner's PC.
"""
import ctypes
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import subprocess
import sys
import tempfile
import time
import psutil
from PIL import Image, ImageStat
from native import Browser, c, g, send_bounded, wait
from inspector_v04 import inspector

PROTECTION=('privacy-unknown','privacy-off','privacy-basic-blocked','privacy-origin-exception','shield-document','downloads-denied')
NAMES=('home-horizontal','home-vertical','home-collapsed','theme','settings','resource','history','bookmarks','home-light','web','small-guide')+PROTECTION
DEST=Path('qa/design-renders-private')
PUBLIC=Path('qa/design-synthetic')
def emit(obj):print('DESIGN_UI '+json.dumps(obj,ensure_ascii=True,allow_nan=False),flush=True)

def mandatory_env():
    if os.name!='nt' or os.getenv('RUNNER_ENVIRONMENT')!='github-hosted' or os.getenv('GITHUB_ACTIONS')!='true':
        raise RuntimeError('disposable hosted only')

def command(app,cmd):send_bounded(app.h,c.WM_COMMAND,cmd)

def labels(app):
    out=[]
    def visit(h,_):
        if g.IsWindowVisible(h):
            # Enumerate only UX labels of the top-level *shell*; the only WebView URL in
            # this harness is loopback. Never enumerate desktop windows, clipboard or files.
            text=g.GetWindowText(h)
            if text:out.append(text)
    g.EnumChildWindows(app.h,visit,None)
    return out

def capture(app,name,theme,screen,*,allowed_uris=()):
    from win32process import GetWindowThreadProcessId
    if name not in NAMES or GetWindowThreadProcessId(app.h)[1]!=app.p.pid or g.GetClassName(app.h)!='NexoraFoundation' or app.p.poll() is not None:
        raise ValueError('capture target must be the owned test browser')
    if not g.IsWindowVisible(app.h) or g.IsIconic(app.h):
        raise ValueError('not visible')
    uri=app.text(14)
    if uri and uri not in allowed_uris and not (re.fullmatch(r'http://127\.0\.0\.1:[0-9]{1,5}/docs/01',uri) or uri in ('about:blank','nexora://guide','data:text/html','Справка NEXORA')):
        raise ValueError('unexpected address, do not export')
    # Never export a local file/user path, host login, profile token or URL query string.
    if any(re.search(r'(?i)file:|(?<![A-Za-z])[A-Z]:[\\/]|\\\\|(?:https?://(?!127\.0\.0\.1:[0-9]+(?:[/\s]|$)|example\.invalid(?:[/\s]|$)))',s) for s in labels(app)):
        raise ValueError('non-fixture content, do not export')
    time.sleep(.15);target=DEST/(name+'.png');app.shot(str(target))
    with Image.open(target) as im:im.verify()
    with Image.open(target) as im:
        if im.format!='PNG' or im.width<400 or im.height<250 or max(ImageStat.Stat(im.convert('RGB')).stddev)<8:raise ValueError('invalid native capture')
        size=list(im.size)
    rec={'name':target.name,'screen':screen,'theme':theme,'pixels':size,'client_px':list(g.GetClientRect(app.h))[2:],
         'window_dpi':ctypes.windll.user32.GetDpiForWindow(app.h), 'outer_rect_px':list(g.GetWindowRect(app.h)),
         'method':'PrintWindow(exact owned NexoraFoundation HWND, PW_RENDERFULLCONTENT)','sha256':hashlib.sha256(target.read_bytes()).hexdigest()}
    emit(dict(event='captured_own_window',**rec));return rec

def main():
    mandatory_env()
    # Restrict everything to our fresh temporary QA profile and a synthetic loopback fixture.
    sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'benchmarks'))
    import design_compare as dc
    import resource_lab as r
    from protocol import reserve_bytes
    import http.server,threading
    DEST.mkdir(parents=True,exist_ok=False)
    ident=r.fingerprints(r.native.exe)
    source=subprocess.check_output(['git','rev-parse','HEAD'],text=True).strip()
    tree=subprocess.check_output(['git','rev-parse','HEAD^{tree}'],text=True).strip()
    captures=[]; passed=[]; stage='launch'; app=None;s=None
    def package(status):
        # Only previously validated files enter the export directory. An incomplete/failed
        # capture can exist in DEST and will never get uploaded. A signed-in desktop is not read.
        import shutil
        if not captures or r.fingerprints(r.native.exe)!=ident:return
        PUBLIC.mkdir(parents=True,exist_ok=False)
        for rec in captures:
            name=rec['name']; src=DEST/name
            if (name not in {n+'.png' for n in NAMES} or src.is_symlink() or
                hashlib.sha256(src.read_bytes()).hexdigest()!=rec['sha256']):
                raise ValueError('capture changed before export')
            shutil.copyfile(src,PUBLIC/name)
        summary={'source':source,'tree':tree,**ident,'kind':'GITHUB_HOSTED_WINDOWS_OWN_HWND_SYNTHETIC_ONLY',
                 'status':status,'verified_screens':len(captures),'captures':[dict(source=source, tree=tree, **ident, **item) for item in captures],'checks':passed}
        (PUBLIC/'manifest.json').write_text(json.dumps(summary,ensure_ascii=True,indent=2),encoding='utf-8')
    def mark(k):passed.append(k);emit({'verified':k})
    guard=psutil.virtual_memory();r.lab.reserve=reserve_bytes(guard.total,guard.available,True)
    r.lab.guard()
    try:
        # --qa (not --qa=<numeric>) intentionally selects the production-sized local guide.
        app=Browser();g.MoveWindow(app.h,0,0,1366,768,True)
        proc=psutil.Process(app.p.pid)
        if proc.children(recursive=True):raise ValueError('engine started on native home')
        captures.append(capture(app,'home-horizontal','default','home.horizontal'));mark('native-home-no-engine')
        def rect(i):return g.GetWindowRect(app.control(i))
        def vis(i):return bool(g.IsWindowVisible(app.control(i)))
        # Derive chrome geometry, not just command acknowledgement; web state is tested below.
        stage='layout';home=rect(100);command(app,41)
        wait(lambda:rect(100)!=home)
        vertical=rect(100);captures.append(capture(app,'home-vertical','default','home.vertical'))
        command(app,42);wait(lambda:rect(100)!=vertical)
        captures.append(capture(app,'home-collapsed','default','home.collapsed'))
        command(app,40);wait(lambda:rect(100)==home);mark('actual-native-layouts-change-and-return')
        stage='screens';command(app,43);wait(lambda:vis(63))
        captures.append(capture(app,'settings','default','settings.general'));command(app,63)
        command(app,44);wait(lambda:vis(63))
        captures.append(capture(app,'theme','default','settings.appearance'));command(app,63)
        with inspector(app) as data:
            if 'V03 live=0;' not in data:raise ValueError('controller on native home')
            captures.append(capture(app,'resource','default','resource.center'))
        for cmd,name in ((24,'history'),(23,'bookmarks')):
            command(app,cmd);wait(lambda:vis(62) and not vis(64) and 'Пока нет' in app.text(62));captures.append(capture(app,name,'default',name));command(app,63)
        command(app,28);captures.append(capture(app,'home-light','toggled-light','home.horizontal'))
        # Check actual palette difference to prevent a false design pass from only text changing.
        with Image.open(DEST/'home-horizontal.png') as a, Image.open(DEST/'home-light.png') as b:
            brightness=[ImageStat.Stat(x.convert('L')).mean[0] for x in (a,b)]
            if abs(brightness[0]-brightness[1])<35:raise ValueError('no substantial palette contrast')
        command(app,28);mark('six-native-screens-and-theme')
        stage='size'; sizes=[]
        for w,h in ((1024,600),(1280,720),(1366,768),(1920,1080),(2560,1440),(3840,2160),(800,500)):
            g.MoveWindow(app.h,0,0,w,h,True)
            def observed_bounds():
                client=g.GetClientRect(app.h)
                l,t,rr,bb=rect(14)
                al,at=g.ScreenToClient(app.h,(l,t));br,bottom=g.ScreenToClient(app.h,(rr,bb))
                return (client[2],client[3],al,at,br,bottom)
            def inside():
                cw,ch,al,at,br,bb=observed_bounds()
                return vis(14) and 0<=al<br<=cw+2 and 0<=at<bb<=ch+2
            # WM_SIZE posts layout; a visible edit can briefly retain the previous client geometry.
            try:wait(inside,5)
            except TimeoutError:
                emit({'geometry_failure':{'requested_outer':[w,h],'client_and_address':list(observed_bounds())}})
                raise
            obs=observed_bounds();row={'requested_outer':[w,h],'actual_client':list(obs[:2]),
                'actual_outer':list(g.GetWindowRect(app.h))[2:],'address_client':list(obs[2:]),
                'actual_dpi':ctypes.windll.user32.GetDpiForWindow(app.h)}
            sizes.append(row);emit({'verified_bounds':row})
        emit({'sizes':sizes,'other_dpi_and_mixed':'NOT_RUN: physical DPI not faked by sending WM_DPICHANGED'})
        g.MoveWindow(app.h,0,0,1366,768,True)
        g.ShowWindow(app.h,c.SW_MINIMIZE);wait(lambda:g.IsIconic(app.h))
        g.ShowWindow(app.h,c.SW_RESTORE);wait(lambda:not g.IsIconic(app.h));mark('seven-viewport-requests-and-minimize-restore')
        stage='web';s=http.server.ThreadingHTTPServer(('127.0.0.1',0),dc.Handler);s.hits=set()
        threading.Thread(target=s.serve_forever,daemon=True).start()
        url=f'http://127.0.0.1:{s.server_port}/docs/01';app.click(1);app.go(url)
        with tempfile.TemporaryDirectory() as d:
            picture=Path(d)/'own.png'
            wait(lambda:dc.action_ready(app,1,1,url,picture),30)
            if dc.painted(dc.frame(app,picture),2):raise ValueError('wrong page passes oracle')
            captures.append(capture(app,'web','default','web.loopback'))
            for k in range(100):
                command(app,28); app.click(100+k%2)
                if not r.caption(app,k%2,1):raise ValueError('wrong active tab')
            wait(lambda:dc.action_ready(app,1,1,url,picture),20)
            command(app,41);wait(lambda:dc.action_ready(app,1,1,url,picture),12)
            command(app,42);wait(lambda:dc.action_ready(app,1,1,url,picture),12)
            command(app,40);wait(lambda:dc.action_ready(app,1,1,url,picture),12)
            command(app,43);wait(lambda:vis(63) and not dc.painted(dc.frame(app,picture),1),12)
            command(app,63);wait(lambda:dc.action_ready(app,1,1,url,picture),12)
            if 1 not in s.hits:raise ValueError('loopback not loaded')
            mark('100-theme-and-tab-changes-and-web-hidden-for-panel')
        stage='small-guide';command(app,32)
        wait(lambda:any(app.text(100+i)=='Справка NEXORA' for i in range(3)),30)
        from pywinauto import Desktop
        doc=Desktop(backend='uia').window(handle=app.h)
        wait(lambda:any('Вкладки и память' in w.window_text() for w in doc.descendants(control_type='Text')),12)
        captures.append(capture(app,'small-guide','default','production-sized-guide'));mark('production-sized-guide-uia-visible-heading')
        stage='keyboard';g.SetForegroundWindow(app.h)
        # Direct real keyboard input is limited to this foreground test window; never type into unrelated UI.
        from pywinauto.keyboard import send_keys
        def keys(k):
            if g.GetForegroundWindow()!=app.h:raise ValueError('focus left owned app')
            send_keys(k,pause=.03)
        keys('^l')
        from win32process import GetWindowThreadProcessId
        class GuiInfo(ctypes.Structure):
            _fields_=[('size',ctypes.c_ulong),('flags',ctypes.c_ulong)]+[(s,ctypes.c_void_p) for s in
                ('active','focus','capture','menu','move','caret')]+[('rect',ctypes.c_long*4)]
        def input_focus():
            info=GuiInfo();info.size=ctypes.sizeof(info)
            ok=ctypes.windll.user32.GetGUIThreadInfo(GetWindowThreadProcessId(app.h)[0],ctypes.byref(info))
            return info.focus if ok else None
        wait(lambda:input_focus()==app.edit,6)
        keys('^t');wait(lambda:r.caption(app,3,3),6)
        keys('^w');wait(lambda:r.caption(app,2,2),6)
        keys('^1');wait(lambda:r.caption(app,0,2),6)
        keys('^{TAB}');wait(lambda:r.caption(app,1,2),6);mark('real-foreground-ctrl-L-T-W-1-Tab')
        app.close();assert app.p.returncode==0;app=None
        stage='owned-protection-screens';app=Browser()
        # A new empty ephemeral QA profile; no drawer is photographed from a real profile.
        from design_protection_v05 import collect
        def take(name, screen, allowed=()):
            captures.append(capture(app,name,'default',screen,allowed_uris=allowed))
        collect(app,take)
        mark('privacy-confirmed-and-unknown-origins-allow-block-exception-download-denial')
        if len(captures)!=len(NAMES) or {v['name'] for v in captures}!={n+'.png' for n in NAMES}:raise ValueError('wrong capture manifest')
        if len({v['sha256'] for v in captures})!=len(NAMES):raise ValueError('duplicate screen capture')
        app.close();assert app.p.returncode==0;app=None
        if r.fingerprints(r.native.exe)!=ident:raise ValueError('binary changed')
        package('COMPLETE')
        emit({'status':'COMPLETE','captures':len(captures),'source':source,'tree':tree,**ident})
    except Exception as e:
        emit({'status':'FAIL','stage':stage,'error':type(e).__name__})
        if not PUBLIC.exists():package('PARTIAL')
        raise SystemExit(2)
    finally:
        if app:app.close()
        if s:s.shutdown();s.server_close()

if __name__=='__main__':main()
