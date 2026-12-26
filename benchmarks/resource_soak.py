"""A bounded 30-minute disposable *hosted* integration check; no physical claims."""
import argparse
from contextlib import ExitStack
import http.server
import json
import os
import pathlib
import secrets
import tempfile
import threading
import time
import psutil
from pywinauto import Desktop
import resource_lab as r
from resource_protocol import safe_sample
from protocol import reserve_bytes

# Synthetic in-memory state exists only after a real UIA invocation. A reload loses it.
HTML=b"""<!doctype html><meta charset=utf-8><title>SYNTH EMPTY</title>
<h1>Volatile test note</h1><input id=x value="">
<button onclick="note='guest-'+Math.random();x.value=note;document.title='SYNTH STARTED'">Create synthetic draft</button>
<button onclick="document.title=(note!==''&&x.value===note)?'SYNTH ALIVE '+(++k):'SYNTH LOST'">Check synthetic draft</button>
<script>let note='',k=0;</script>"""
class Draft(http.server.BaseHTTPRequestHandler):
    def log_message(self,*a):pass
    def do_GET(self):
        if self.path!='/scratch':self.send_error(404);return
        body=getattr(self.server,'body',HTML)
        self.server.loads+=1;self.send_response(200);self.send_header('Content-Length',str(len(body)))
        self.send_header('Content-Type','text/html');self.send_header('Cache-Control','no-store');self.end_headers()
        try:self.wfile.write(body)
        except OSError:pass

def invoke(window,label):
    # The window is already matched to the owned process. No desktop-wide input or clipboard.
    button=Desktop(backend='uia').window(handle=window).child_window(title=label,control_type='Button')
    button.wait('visible enabled',timeout=10)
    button.wrapper_object().invoke()

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('--minutes',type=int,choices=(30,60),default=30)
    parser.add_argument('--v05',action='store_true')
    args=parser.parse_args();minutes=args.minutes
    label='V05' if args.v05 else ('V04' if minutes==60 else 'V03')
    if os.name!='nt' or os.environ.get('GITHUB_ACTIONS')!='true' or os.getenv('RUNNER_ENVIRONMENT')!='github-hosted':
        raise RuntimeError('Hosted Windows only')
    idle=psutil.virtual_memory();r.lab.reserve=reserve_bytes(idle.total,idle.available,True)
    exe=pathlib.Path('target/release/nexora.exe').resolve(strict=True)
    identity=r.fingerprints(exe)
    print(label+'_SOAK_BUILD',json.dumps(identity),flush=True)
    server=http.server.ThreadingHTTPServer(('127.0.0.1',0),Draft)
    server.loads=0;threading.Thread(target=server.serve_forever,daemon=True).start()
    # Optional exact V0.5 synthetic Shield circuit. Keep draft HTML and tests separate
    # from operational user profiles and arbitrary URLs.
    assets_stack=ExitStack(); f=None
    shield_expected={'useful':1}
    if args.v05:
        from shield_fixture import fixture
        from shield_overhead import privacy
        f=assets_stack.enter_context(fixture())
        f.pages.append(f'http://127.0.0.1:{server.server_port}')
        script="""<script>
        (async()=>{const origin='__ORIGIN__';
         function load(p){return new Promise(done=>{let s=document.createElement('script');s.src=origin+p;s.onload=s.onerror=done;document.head.append(s);});}
         await load('/useful.js');await load('/ad.js');
         let tracking=0;try{const r=await fetch(origin+'/tracker',{cache:'no-store'});tracking=Number(r.ok);}catch(e){}
         document.title='SYNTH SHIELD '+Number(!!window.useful)+'/'+Number(!!window.ad)+'/'+tracking;
        })();</script>""".replace('__ORIGIN__',f.assets).encode()
        server.body=HTML+script
    token=str(secrets.randbits(96));profile=pathlib.Path(tempfile.gettempdir())/('NexoraQA-'+token)
    profile.mkdir(exist_ok=False);key=(profile.lstat().st_dev,profile.lstat().st_ino)
    app=None;success=False;normal=False;stage='start';t=None;checks=0
    def log(row):
        print(label+'_SOAK '+json.dumps(row,separators=(',',':'),allow_nan=False),flush=True)
    try:
        r.lab.guard()
        r.native.exe=exe;app=r.Browser('--qa='+token)
        app.click(6);assert app.text(6)=='Office Lite'
        if f is not None:assert 'Shield: Basic' in privacy(app,'Basic')
        app.click(1);app.go(f'http://127.0.0.1:{server.server_port}/scratch')
        r.lab.checked_wait(lambda:r.row_text(app,1)==('SYNTH SHIELD 1/0/0' if f is not None else 'SYNTH EMPTY'),20)
        if f is not None and f.snapshot()!=shield_expected:raise ValueError('initial network effect mismatch')
        invoke(app.h,'Create synthetic draft')
        r.lab.checked_wait(lambda:r.row_text(app,1)=='SYNTH STARTED',10)
        with tempfile.TemporaryDirectory(prefix='nxb-soak-frame-') as tmp:
            picture=pathlib.Path(tmp)/'owned.png'
            stage='open_readers'
            # Native Home + draft + four known-safe reader cards: adaptive slot binding is checked before each click.
            for idx in range(2,6):
                r.send_bounded(app.h,r.c.WM_COMMAND,32)
                r.lab.checked_wait(lambda:r.nav_ready(app,idx,idx,picture),25)
            t=time.monotonic()
            for minute in range(minutes+1):
                stage='steady_guard'
                r.lab.guarded_sleep(max(0,t+60*minute-time.monotonic()))
                # Revisit the synthetic draft and confirm volatile state through the *button*;
                # no form value, location or process identifier leaves this fixture.
                stage='draft'
                r.click_row(app,1)
                invoke(app.h,'Check synthetic draft')
                checks+=1
                r.lab.checked_wait(lambda:r.row_text(app,1)==f'SYNTH ALIVE {checks}',12)
                if server.loads!=1:raise RuntimeError('Draft document unexpectedly reloaded')
                if f is not None and f.snapshot()!=shield_expected:raise ValueError('Shield circuit changed network counts')
                idx=2+(minute%4)
                stage='reader'
                r.click_row(app,idx);r.lab.checked_wait(lambda:r.nav_ready(app,idx,5,picture),25)
                state=r.counter(app,False)
                if state['protected']<1 or (minute>1 and state['reclaims']<1):
                    raise RuntimeError('Missing protection/reclaim evidence')
                stats=r.lab.sample(app.p.pid,str(profile/'web'))
                stats['elapsed']=time.monotonic()-t
                log(dict(minute=minute,draft_ok=True,reader_painted=True,counters=state,sample=safe_sample(stats),**({'shield_network_counts':f.snapshot()} if f is not None else {})))
            if f is not None:
                import re
                status=privacy(app,'Basic');m=re.search(r'Blocked:\s*(\d+)',status)
                if not m or int(m[1])!=2:raise ValueError('Shield block counter mismatch')
            success=time.monotonic()-t>=60*minutes and checks==minutes+1 and server.loads==1
    except Exception as ex:
        log(dict(status='FAIL',stage=stage,error=type(ex).__name__))
    finally:
        try:
            if app:
                app.close();normal=app.p.returncode==0 and r.lab.remove_owned_fixture(profile,token,key)
        finally:
            server.shutdown();server.server_close();assets_stack.close()
        complete=success and normal and r.fingerprints(exe)==identity
        log(dict(status=('COMPLETE_INTEGRATED_'+str(minutes)+'M') if complete else 'INCOMPLETE',checks=checks,
                 elapsed_s=round(time.monotonic()-t,3) if t else None,normal_exit_cleanup=normal))
    if not complete:raise SystemExit(2)

if __name__=='__main__':main()
