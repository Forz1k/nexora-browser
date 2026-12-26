"""A bounded 30-minute disposable *hosted* integration check; no physical claims."""
import argparse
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
        self.server.loads+=1;self.send_response(200);self.send_header('Content-Length',str(len(HTML)))
        self.send_header('Content-Type','text/html');self.send_header('Cache-Control','no-store');self.end_headers()
        try:self.wfile.write(HTML)
        except OSError:pass

def invoke(window,label):
    # The window is already matched to the owned process. No desktop-wide input or clipboard.
    button=Desktop(backend='uia').window(handle=window).child_window(title=label,control_type='Button')
    button.wait('visible enabled',timeout=10)
    button.wrapper_object().invoke()

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('--minutes',type=int,choices=(30,60),default=30)
    minutes=parser.parse_args().minutes
    label='V04' if minutes==60 else 'V03'
    if os.name!='nt' or os.environ.get('GITHUB_ACTIONS')!='true' or os.getenv('RUNNER_ENVIRONMENT')!='github-hosted':
        raise RuntimeError('Hosted Windows only')
    idle=psutil.virtual_memory();r.lab.reserve=reserve_bytes(idle.total,idle.available,True)
    exe=pathlib.Path('target/release/nexora.exe').resolve(strict=True)
    identity=r.fingerprints(exe)
    print(label+'_SOAK_BUILD',json.dumps(identity),flush=True)
    server=http.server.ThreadingHTTPServer(('127.0.0.1',0),Draft)
    server.loads=0;threading.Thread(target=server.serve_forever,daemon=True).start()
    token=str(secrets.randbits(96));profile=pathlib.Path(tempfile.gettempdir())/('NexoraQA-'+token)
    profile.mkdir(exist_ok=False);key=(profile.lstat().st_dev,profile.lstat().st_ino)
    app=None;success=False;normal=False;stage='start';t=None;checks=0
    def log(row):
        print(label+'_SOAK '+json.dumps(row,separators=(',',':'),allow_nan=False),flush=True)
    try:
        r.lab.guard()
        r.native.exe=exe;app=r.Browser('--qa='+token)
        app.click(6);assert app.text(6)=='Office Lite'
        app.click(1);app.go(f'http://127.0.0.1:{server.server_port}/scratch')
        r.lab.checked_wait(lambda:r.row_text(app,1)=='SYNTH EMPTY',20)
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
                idx=2+(minute%4)
                stage='reader'
                r.click_row(app,idx);r.lab.checked_wait(lambda:r.nav_ready(app,idx,5,picture),25)
                state=r.counter(app,False)
                if state['protected']<1 or (minute>1 and state['reclaims']<1):
                    raise RuntimeError('Missing protection/reclaim evidence')
                stats=r.lab.sample(app.p.pid,str(profile/'web'))
                stats['elapsed']=time.monotonic()-t
                log(dict(minute=minute,draft_ok=True,reader_painted=True,counters=state,sample=safe_sample(stats)))
            success=time.monotonic()-t>=60*minutes and checks==minutes+1 and server.loads==1
    except Exception as ex:
        log(dict(status='FAIL',stage=stage,error=type(ex).__name__))
    finally:
        try:
            if app:
                app.close();normal=app.p.returncode==0 and r.lab.remove_owned_fixture(profile,token,key)
        finally:
            server.shutdown();server.server_close()
        complete=success and normal and r.fingerprints(exe)==identity
        log(dict(status=('COMPLETE_INTEGRATED_'+str(minutes)+'M') if complete else 'INCOMPLETE',checks=checks,
                 elapsed_s=round(time.monotonic()-t,3) if t else None,normal_exit_cleanup=normal))
    if not complete:raise SystemExit(2)

if __name__=='__main__':main()
