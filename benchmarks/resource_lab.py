"""One isolated hosted Windows VM per tab count; no public binaries or private content."""
import argparse
import ctypes
import hashlib
import http.server
import json
import os
import pathlib
import re
import secrets
import sys
import tempfile
import threading
import time
from statistics import median

import psutil
from PIL import Image, ImageChops
from resource_protocol import ARMS, PREFIX, analyze, compact_counts, rotation, safe_sample
import run as lab
import native
from native import Browser, c, g, send_bounded, visible
from protocol import reserve_bytes, validate_plan, PressureStop

def digest(file):
    return hashlib.sha256(file.read_bytes()).hexdigest()

def fingerprints(path):
    dll=path.with_name('WebView2Loader.dll')
    return {'exe_sha256':digest(path), 'beside_loader_sha256':digest(dll) if dll.is_file() else None}

def make_http():
    template=pathlib.Path('apps/desktop/assets/reading-card.html').read_bytes()
    if template.count(b'<!--ROWS-->')!=1: raise RuntimeError('Fixture source mismatch')
    body=template.replace(b'<!--ROWS-->', b'<p>NEXORA reference row.</p>'*4096)
    class Handler(http.server.BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_GET(self):
            if not re.fullmatch(r'/card/[0-9]{1,2}',self.path):
                self.send_error(404);return
            self.server.pages.add(self.path)
            self.send_response(200);self.send_header('Cache-Control','no-store')
            self.send_header('Content-Type','text/html; charset=utf-8')
            self.send_header('Content-Length',str(len(body)));self.end_headers()
            try:self.wfile.write(body)
            except OSError:pass
    server=http.server.ThreadingHTTPServer(('127.0.0.1',0),Handler)
    server.pages=set()
    threading.Thread(target=server.serve_forever,daemon=True).start()
    return server,hashlib.sha256(body).hexdigest()

def painted(app,shot):
    app.shot(str(shot))
    with Image.open(shot) as im:
        im=im.crop((0,80,min(im.width,560),min(im.height,540))).convert('RGB')
    # Distinct stripe alignment, same ordering as the authored fixture; no full desktop capture.
    boxes=[]
    for target in ((20,173,169),(235,112,32)):
        d=ImageChops.difference(im,Image.new("RGB",im.size,target))
        r,gc,b=d.split()
        mask=ImageChops.lighter(ImageChops.lighter(r,gc),b).point(lambda v:255 if v<=9 else 0)
        box=mask.getbbox()
        if not box or mask.histogram()[255]<250: return False
        boxes.append(box)
    a,b=boxes
    return (abs(a[0]-b[0])<8 and a[2]-a[0]>=50 and b[2]-b[0]>=50 and
            2<=b[1]-a[1]<=48 and abs(a[3]-b[1])<=12)

def counter(app,old):
    # Use the same control and WM_CLOSE sequence as the known V0.2 recovery check.
    # A Win32 MessageBox HWND can exist before its static children are populated.
    g.PostMessage(app.control(7),c.BM_CLICK,0,0)
    # New native surface and historic MessageBox are different UI implementations.
    # Never confuse the baseline modal with a candidate inline inspector.
    from inspector_v04 import inline, inspector
    if not old and inline(app):
        with inspector(app, opened=True) as body:
            return compact_counts(body, False)
    def owned():
        # A visible dialog alone isn't enough: use PID + class + exact caption + owner.
        for h in visible(app.p.pid,'#32770'):
            try:
                if g.GetWindow(h,c.GW_OWNER)==app.h and g.GetWindowText(h).rstrip().endswith("Ресурсы"):
                    return h
            except OSError:
                continue
        return None
    dlg=None
    def parse():
        parts=[]
        # FindWindowExW returns NULL at normal list end; unlike GetDlgItem it
        # does not raise pywintypes.error when a transient control isn't created yet.
        find=ctypes.windll.user32.FindWindowExW
        find.argtypes=(ctypes.c_void_p,ctypes.c_void_p,ctypes.c_wchar_p,ctypes.c_wchar_p)
        find.restype=ctypes.c_void_p
        child=0
        for _ in range(32):
            child=find(dlg,child,"Static",None)
            if not child:break
            buff=ctypes.create_unicode_buffer(8193)
            send_bounded(child,c.WM_GETTEXT,len(buff),ctypes.addressof(buff))
            parts.append(buff.value)
        try:return compact_counts('\n'.join(parts),old)
        except ValueError:return None
    try:
        dlg=lab.checked_wait(owned,12)
        # Standard MessageBox may initialize Text after its top-level HWND is visible.
        try:
            from pywinauto import Desktop
            root=Desktop(backend="uia").window(handle=dlg)
            nodes=root.descendants(control_type="Text")
            if g.IsWindow(dlg) and owned()==dlg:
                parts=[v.window_text() for v in nodes if v.process_id()==app.p.pid]
                try:return compact_counts("\n".join(parts),old)
                except ValueError:pass
        except (RuntimeError, ValueError, OSError, AttributeError):
            pass
        return lab.checked_wait(parse,8)
    finally:
        if dlg is None:
            dlg=owned()
        if dlg and g.IsWindow(dlg) and owned()==dlg:
            g.PostMessage(dlg,c.WM_CLOSE,0,0)
            lab.checked_wait(lambda:not g.IsWindow(dlg),8)

def caption(app,idx,n):
    return bool(re.search(rf'\b{idx+1}\s*/\s*{n+1}\s*$',g.GetWindowText(app.h)))

def visible_rows(app):
    """Map real currently visible tab controls to logical positions; QA never materializes a hidden tab to inspect it."""
    from inspector_v04 import inline
    prop=ctypes.windll.user32.GetPropW; prop.argtypes=[ctypes.c_void_p,ctypes.c_wchar_p];prop.restype=ctypes.c_void_p
    modern=bool(inline(app))
    caption_text=g.GetWindowText(app.h);current=re.search(r'(\d+)\s*/\s*(\d+)\s*$',caption_text)
    mapping={}
    for slot in range(24 if modern else 6):
        try:h=app.control(100+slot)
        except OSError:continue
        if not h or not g.IsWindowVisible(h):continue
        if modern:
            pos=prop(h,'NEXORA.LogicalTabIndex')
            if not pos:continue
            idx=pos-1
        else:
            if not current:continue
            idx=6*((int(current[1])-1)//6)+slot   # only legacy V03 fixed strip
        if idx in mapping:raise ValueError('duplicate logical row')
        mapping[idx]=100+slot
    return mapping

def seek_row(app,idx):
    """Bring a logical row into VIEW without selecting or navigating a document."""
    from inspector_v04 import inline
    for _ in range(100):
        rows=visible_rows(app)
        if idx in rows:return rows[idx]
        if not rows or not inline(app):raise ValueError('target row not observable')
        before=tuple(sorted(rows));direction=59 if idx<min(rows) else 60
        send_bounded(app.h,c.WM_COMMAND,direction)
        lab.checked_wait(lambda:tuple(sorted(visible_rows(app)))!=before,4)
    raise ValueError('exhausted bounded tab strip')

def click_row(app,idx):
    control=seek_row(app,idx)
    # Re-check binding after a control was recycled, before the actual user action.
    if visible_rows(app).get(idx)!=control:raise ValueError('changed logical target')
    send_bounded(app.control(control),c.BM_CLICK)

def row_text(app,idx):
    active=visible_rows(app).get(idx)
    return app.text(active) if active is not None else ''

def nav_ready(app,idx,total,shot,url=None):
    if not (caption(app,idx,total) and app.text(4)=="Обновить"
            and row_text(app,idx)=="NEXORA READER READY"):
        return False
    if url is not None and app.text(14)!=url:return False
    return painted(app,shot)

def trial(n,attempt,arm,exe,base_exe):
    native.exe = base_exe if arm=='v02_http' else exe
    expected_bin=fingerprints(native.exe)
    isreader='reader' in arm
    office='office' in arm
    old=arm=='v02_http'
    token=str(secrets.randbits(96))
    path=pathlib.Path(tempfile.gettempdir())/('NexoraQA-'+token)
    path.mkdir(exist_ok=False)
    ident=(path.lstat().st_dev,path.lstat().st_ino)
    app=None
    s=None
    stage="before_launch"
    row=dict(n=n,attempt=attempt,arm=arm,result="INCOMPLETE",painted=0,ready_ms=[],
             samples=[],switches=[],normal_exit_cleanup=False,binary_unchanged=False)
    try:
        lab.guard()
        s, row['payload_sha256']=make_http()
        base=f'http://127.0.0.1:{s.server_port}/card/'
        app=Browser('--qa='+token)
        row['native_visible_ms']=app.ms
        row.update(expected_bin)
        stage='mode'
        if office:
            app.click(6);assert app.text(6)=='Office Lite'
        else: assert app.text(6)=='Balanced'
        # Identical logical tab count: one empty native home plus n materialized real documents.
        with tempfile.TemporaryDirectory(prefix='nxb-capture-') as snapdir:
            shot=pathlib.Path(snapdir)/'frame.png'
            stage='load'
            for i in range(1,n+1):
                lab.guard();t=time.monotonic()
                if isreader:
                    send_bounded(app.h,c.WM_COMMAND,32)
                else:
                    app.click(1);app.go(base+str(i))
                    lab.checked_wait(lambda:'/card/'+str(i) in s.pages,20)
                lab.checked_wait(lambda:nav_ready(app,i,i,shot,None if isreader else base+str(i)),25)
                row['ready_ms'].append(round((time.monotonic()-t)*1000,1))
                row['painted']+=1
            stage='settle'
            # Every arm has the same pre-measurement idle window. Never expedite scheduler.
            lab.guarded_sleep(8+2*n)
            stage='before_counter'
            row['before_counts']=counter(app,old)
            stage='steady'
            result=lab.measure(app.p.pid,duration=6,profile=str(path/'web'))
            row['samples']=[safe_sample(z) for z in result['samples']]
            row['cpu_norm']=result['cpu_percent_of_all_threads']
            row['churn']=result['process_churn']
            row['logical_threads']=psutil.cpu_count()
            stage='after_counter'
            row['after_counts']=counter(app,old)
            # Sample switch/action-to-paint separately, not DOM timing; 6/trial = 30 events/arm.
            stage='switch'
            for idx in [n-1,n]*3:
                label=app.text(seek_row(app,idx))
                cold=label.startswith('↥')
                t=time.monotonic()
                click_row(app,idx)
                lab.checked_wait(lambda:nav_ready(app,idx,n,shot,None if isreader else base+str(idx)),25)
                row['switches'].append(dict(was_discarded=cold,ms=round(1000*(time.monotonic()-t),2)))
        row['result']='OK'
    except PressureStop:row['result']='ABORTED_RESOURCE_PRESSURE'
    except (Exception, KeyboardInterrupt) as ex:
        row['result']='BLOCKED_'+stage+'_'+type(ex).__name__
        # Numeric OS error plus fixed diagnostic booleans only; no title, URI or arbitrary exception messages.
        code=getattr(ex,'winerror',None)
        row['winerror']=code if type(code) is int else None
        if stage in ('load','switch') and app:
            try:row['last_probe']=dict(selected=caption(app,i,i) if stage=='load' else caption(app,idx,n),
                fixture_title=row_text(app,i if stage=='load' else idx)=='NEXORA READER READY',
                navigation_finished=app.text(4)=='Обновить')
            except Exception:pass
    finally:
        if s:
            s.shutdown();s.server_close()
        try:
            if app:
                app.close()
                row['normal_exit_cleanup']=app.p.returncode==0 and lab.remove_owned_fixture(path,token,ident)
            elif not any(path.iterdir()):
                row['normal_exit_cleanup']=lab.remove_owned_fixture(path,token,ident)
        except Exception:row['normal_exit_cleanup']=False
        row['binary_unchanged']=fingerprints(native.exe)==expected_bin
        if not (row['normal_exit_cleanup'] and row['binary_unchanged']):
            row['result']+='__FAILED_CLEANUP_OR_HASH'
    return row

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('--candidate',type=pathlib.Path,required=True)
    parser.add_argument('--baseline',type=pathlib.Path,required=True)
    parser.add_argument('--tabs',type=int,choices=(3,5,10),required=True)
    args=parser.parse_args()
    if os.name!='nt' or os.environ.get('GITHUB_ACTIONS')!='true':
        parser.error('Hosted disposable Windows only; use the separate bounded physical smoke.')
    # Absolute candidate file and directory with spaces and Cyrillic are used for EVERY launch.
    exe=args.candidate.resolve(strict=True);base=args.baseline.resolve(strict=True)
    if exe==base or digest(exe)==digest(base):raise ValueError('Expected distinct builds')
    idle=psutil.virtual_memory()
    validate_plan(idle.total,[args.tabs],True);lab.reserve=reserve_bytes(idle.total,idle.available,True)
    os.environ['NEXORA_SETTLE_SECONDS']='2'
    out=pathlib.Path('qa')/f'resource-{args.tabs}.jsonl'
    rows=[]
    with out.open('x',encoding='utf-8') as f:
        for i in range(5):
            for arm in rotation(i):
                r=trial(args.tabs,i,arm,exe,base);rows.append(r)
                line=json.dumps(r,separators=(',',':'),allow_nan=False)
                f.write(line+'\n');f.flush()
                print(PREFIX+line,flush=True)
                if r['result']!='OK':raise SystemExit(2)
    print('V03_AGGREGATE '+json.dumps(analyze(rows,[args.tabs])),flush=True)

if __name__=='__main__':main()
