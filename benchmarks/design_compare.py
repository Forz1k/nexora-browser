"""Hosted-only paired V03/V04 on ONE VM per count. No public media or binary artifacts."""
import argparse
import ctypes
from contextlib import contextmanager
import hashlib
import http.server
import json
import os
import pathlib
import re
import secrets
import subprocess
import tempfile
import threading
import time

import psutil
from PIL import Image, ImageChops
import resource_lab as r
from inspector_v04 import inline, inspector
from resource_protocol import safe_sample
from design_protocol import gates
from protocol import reserve_bytes, validate_plan

def emit(tag,row):
    print(tag+' '+json.dumps(row,ensure_ascii=True,separators=(',',':'),allow_nan=False),flush=True)

def tint(i):
    # Different page = different painted marker, same byte-sized fixed dimensions and padding.
    return (35+11*i, 56+7*i, 222-9*i)

def page(i):
    return ("""<!doctype html><meta charset=utf-8><meta http-equiv=Content-Security-Policy content="default-src 'none';style-src 'unsafe-inline'">
<title>Design sample %02d</title><style>body{background:#fafafa;font:16px system-ui} b{display:block;width:144px;height:20px;margin-left:20px;background:#%02x%02x%02x} b+b{background:#fea11d}</style>
<b></b><b></b><h1>Local protected document %02d</h1>"""%(i,*tint(i),i)+'<p>Fixed synthetic short paragraph.</p>'*70).encode()

class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self,*a):pass
    def do_GET(self):
        m=re.fullmatch(r'/docs/(\d{2})',self.path)
        if not m or int(m[1]) not in range(1,11):self.send_error(404);return
        idx=int(m[1]);body=page(idx);self.server.hits.add(idx)
        self.send_response(200);self.send_header('Content-Type','text/html;charset=utf-8')
        self.send_header('Cache-Control','no-store');self.send_header('Content-Length',str(len(body)));self.end_headers()
        try:self.wfile.write(body)
        except OSError:pass

def painted(im,idx):
    # Check two sizeable contiguous horizontal runs on the same scanline interval
    # rather than all pixels of either color. One unrelated antialiased caption
    # pixel cannot inflate a global bounding box. Anchor positions are layout-independent.
    masks=[]
    for color in (tint(idx),(254,161,29)):
        channels=ImageChops.difference(im,Image.new('RGB',im.size,color)).split()
        mask=ImageChops.lighter(ImageChops.lighter(channels[0],channels[1]),channels[2]).point(lambda x:255 if x<4 else 0)
        masks.append(mask.tobytes())
    w,h=im.size
    run=re.compile(b'\xff{96,}')
    def spans(mask,y):
        return [(m.start(),m.end()) for m in run.finditer(mask[y*w:(y+1)*w])]
    # The physical 144x20 CSS swatches scale with DPI. Require a solid two-color
    # *region* (three neighboring sampled lines of each color), in the expected order.
    def overlap(a,b):return min(a[1],b[1])-max(a[0],b[0])
    for y in range(0,h-10,3):
        for a in spans(masks[0],y):
            if not all(any(overlap(a,v)>=96 for v in spans(masks[0],z)) for z in (y+3,y+6)):continue
            for z in range(y+8,min(h-6,y+65),3):
                for b in spans(masks[1],z):
                    if (abs(a[0]-b[0])<=4 and abs(a[1]-b[1])<=5 and
                        all(any(overlap(b,v)>=96 for v in spans(masks[1],t)) for t in (z+3,z+6))):return True
    return False

def frame(app,path):
    app.shot(path)
    with Image.open(path) as im:return im.convert('RGB')

def action_ready(app,idx,n,url,path):
    if not (r.caption(app,idx,n) and app.text(14)==url and app.text(4)=='Обновить'):
        return False
    return painted(frame(app,path),idx)

def gui_resources(pid):
    # The process handle, not a sampled PID later reopened under the same name.
    k=ctypes.windll.kernel32; u=ctypes.windll.user32
    k.OpenProcess.argtypes=[ctypes.c_ulong,ctypes.c_int,ctypes.c_ulong];k.OpenProcess.restype=ctypes.c_void_p
    h=k.OpenProcess(0x0400,0,pid)
    if not h:return {'gdi_objects':None,'shell_handles':None}
    try:
        g=u.GetGuiResources;g.argtypes=[ctypes.c_void_p,ctypes.c_ulong]
        count=ctypes.c_ulong()
        k.GetProcessHandleCount.argtypes=[ctypes.c_void_p,ctypes.POINTER(ctypes.c_ulong)]
        return {'gdi_objects':g(h,0) or None,'shell_handles':count.value if k.GetProcessHandleCount(h,ctypes.byref(count)) else None}
    finally:k.CloseHandle.argtypes=[ctypes.c_void_p];k.CloseHandle(h)

@contextmanager
def panel(app,arm,v05=False):
    if arm=='candidate' or v05:
        with inspector(app) as body:
            if 'V03 live=0;' not in body:raise ValueError('home requires no controller')
            yield
    else:
        r.g.PostMessage(app.control(7),r.c.BM_CLICK,0,0)
        def dialog():
            for h in r.visible(app.p.pid,'#32770'):
                try:
                    if r.g.GetWindow(h,r.c.GW_OWNER)==app.h and r.g.GetWindowText(h).rstrip().endswith('Ресурсы'):return h
                except OSError:pass
        h=r.lab.checked_wait(dialog,12)
        try:yield
        finally:
            if dialog()==h:r.g.PostMessage(h,r.c.WM_CLOSE,0,0);r.lab.checked_wait(lambda:not r.g.IsWindow(h))

def configure_shield(app,arm):
    if arm=='base':return 'NOT_IMPLEMENTED'
    # Actual native privacy panel and toggle. Assert readback and exit; no hidden switch.
    r.send_bounded(app.h,r.c.WM_COMMAND,364)
    def state():
        if not inline(app) or not r.g.IsWindowVisible(app.control(62)):return None
        text=app.text(62)
        if 'Shield: Off' in text:return 'OFF'
        if 'Shield: Basic' in text:return 'BASIC'
        return None
    status=r.lab.checked_wait(state,12)
    if status!='OFF':
        if not r.g.IsWindowVisible(app.control(340)):raise ValueError('Shield control invisible')
        app.click(340)
        r.lab.checked_wait(lambda:state()=='OFF',12)
    r.send_bounded(app.h,r.c.WM_COMMAND,63)
    r.lab.checked_wait(lambda:not r.g.IsWindowVisible(app.control(62)),8)
    return 'OFF'

def runtime_version(pid,directory):
    # Version comes from actual WebView2 child image in the exact QA profile/tree.
    import win32api
    versions=set()
    for p in r.lab.group(pid,directory):
        try:
            if p.name().lower()!='msedgewebview2.exe':continue
            if not p.is_running():continue
            v=win32api.GetFileVersionInfo(p.exe(),'\\')
            versions.add('.'.join(str(x) for x in (v['ProductVersionMS']>>16,v['ProductVersionMS']&65535,
                                                  v['ProductVersionLS']>>16,v['ProductVersionLS']&65535)))
        except (psutil.Error,OSError,KeyError):continue
    return next(iter(versions)) if len(versions)==1 else None

def trial(args,arm,index,server,tmp):
    n=args.tabs;r.native.exe=getattr(args,arm)
    ident=r.fingerprints(r.native.exe)
    token=str(secrets.randbits(96));profile=pathlib.Path(tempfile.gettempdir())/('NexoraQA-'+token)
    profile.mkdir(exist_ok=False);key=profile.lstat()
    directory=str(profile/'web'); app=None; stage='launch'
    rec=dict(n=n,arm=arm,attempt=index,status='INCOMPLETE',clean=False,unchanged=False,
        checks=0,switch_ms=[],page_load_paint_ms=[],mode='Balanced',**ident,
        payload_sha256=hashlib.sha256(b''.join(page(i) for i in range(1,11))).hexdigest())
    try:
        r.lab.guard()
        app=r.Browser('--qa='+token);rec['launch_visible_ms']=app.ms
        # 1366 DIP keeps the final two measured real tabs reachable on both V03 fixed
        # six-slot and V04 adaptive strips for every count. No hidden widget clicks.
        dpi=ctypes.windll.user32.GetDpiForWindow(app.h)
        r.g.MoveWindow(app.h,0,0,round(1366*dpi/96),round(768*dpi/96),True)
        rec['client_px']=list(r.g.GetClientRect(app.h))[2:];rec['dpi']=ctypes.windll.user32.GetDpiForWindow(app.h)
        if not rec['dpi'] or app.text(6)!='Balanced':raise ValueError('unmatched setup')
        if (arm=='candidate' or args.v05) and inline(app) is None:raise ValueError('wrong candidate')
        if args.v05:
            stage='shield-readback'
            rec['shield_state']=configure_shield(app,arm);rec['profile_scope']='fresh_guest'
        url=f'http://127.0.0.1:{server.server_port}/docs/'
        shot=pathlib.Path(tmp)/'own.png'
        if painted(frame(app,shot),1):raise ValueError('native home passed web oracle')
        for i in range(1,n+1):
            stage='open-and-paint';p=url+f'{i:02}';t=time.monotonic();app.click(1);app.go(p)
            r.lab.checked_wait(lambda:action_ready(app,i,i,p,shot),25)
            if i not in server.hits or painted(frame(app,shot),(i%10)+1):raise ValueError('wrong document oracle')
            rec['checks']+=1;rec['page_load_paint_ms'].append(round(1000*(time.monotonic()-t),2))
        stage='steady'; rec['state']=r.counter(app,False)
        if args.v05:
            rec['runtime_version']=runtime_version(app.p.pid,directory) if n else None
            if n and not rec['runtime_version']:raise ValueError('runtime version unavailable')
        measure=r.lab.measure(app.p.pid,duration=6,profile=directory)
        rec.update(steady=[safe_sample(s) for s in measure['samples']],cpu_norm=measure['cpu_percent_of_all_threads'],
                   churn=measure['process_churn'],shell=gui_resources(app.p.pid))
        if not n:
            if any(s['count']!=1 for s in measure['samples']):raise ValueError('unexpected engine child')
            stage='native-panel'
            with panel(app,arm,args.v05):
                rec['panel']=[safe_sample(s) for s in r.lab.measure(app.p.pid,duration=4,profile=directory)['samples']]
        elif n>=3:
            for i in [n-1,n]*3:
                stage='warm-switch';p=url+f'{i:02}'
                if painted(frame(app,shot),i):raise ValueError('same paint before click')
                label='Design sample '+f'{i:02}'
                # Include any necessary strip-scroll in the total operation and record
                # click-to-painted separately (predeclared warm gate = actual click-to-paint).
                before=time.monotonic();ctrl=r.seek_row(app,i)
                if app.text(ctrl)!=label:raise ValueError('wrong logical tab')
                t=time.monotonic();r.send_bounded(app.control(ctrl),r.c.BM_CLICK)
                r.lab.checked_wait(lambda:action_ready(app,i,n,p,shot),25)
                done=time.monotonic()
                rec['switch_ms'].append(round(1000*(done-t),2))
                rec.setdefault('scroll_plus_switch_ms',[]).append(round(1000*(done-before),2))
        if rec['state']!=r.counter(app,False): raise ValueError('controller state changed')
        rec['status']='OK'
    except Exception as e:
        rec.update(status='BLOCKED_OR_FAIL',stage=stage,error=type(e).__name__)
        if stage in ('open-and-paint','warm-switch') and app:
            try:rec['last_probe']=dict(idx=i,caption=r.caption(app,i,i if stage=='open-and-paint' else n),
                exact_url=app.text(14)==p,reload=app.text(4)=='Обновить',expected_paint=painted(frame(app,shot),i),
                server_hit=i in server.hits,sample_title=any(app.text(slot)==f'Design sample {i:02}' for slot in r.visible_rows(app).values()))
            except Exception:pass
    finally:
        try:
            if app:app.close()
            rec['clean']=(app is None or app.p.returncode==0) and r.lab.remove_owned_fixture(profile,token,(key.st_dev,key.st_ino))
        except Exception:pass
        rec['unchanged']=ident==r.fingerprints(r.native.exe)
    return rec

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('--tabs',required=True,type=int,choices=(0,1,3,5,10))
    parser.add_argument('--v05',action='store_true')
    for k in ('base','candidate'):parser.add_argument('--'+k,type=pathlib.Path,required=True)
    a=parser.parse_args()
    if os.name!='nt' or os.getenv('RUNNER_ENVIRONMENT')!='github-hosted' or os.getenv('GITHUB_ACTIONS')!='true':
        parser.error('isolated GitHub-hosted Windows only')
    for k in ('base','candidate'):setattr(a,k,getattr(a,k).resolve(strict=True))
    if r.digest(a.candidate)==r.digest(a.base):raise ValueError('candidate identical to baseline')
    mem=psutil.virtual_memory();r.lab.reserve=reserve_bytes(mem.total,mem.available,True);validate_plan(mem.total,[a.tabs],True)
    os.environ['NEXORA_SETTLE_SECONDS']='2'
    s=http.server.ThreadingHTTPServer(('127.0.0.1',0),Handler);s.hits=set()
    threading.Thread(target=s.serve_forever,daemon=True).start()
    try:
        rows=[]
        with tempfile.TemporaryDirectory() as tmp:
            for i in range(5):
                for arm in (('base','candidate') if i%2==0 else ('candidate','base')):
                    s.hits.clear();row=trial(a,arm,i,s,tmp);rows.append(row);emit('DESIGN_RAW',row)
                    if row['status']!='OK' or not row['clean'] or not row['unchanged']:raise SystemExit(2)
        report=gates(rows,a.tabs,v05=a.v05);emit('DESIGN_RESULT',report)
        if report['status']!='PASS':raise SystemExit(2)
    finally:s.shutdown();s.server_close()

if __name__=='__main__':main()
