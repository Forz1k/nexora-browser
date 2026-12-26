"""Hosted-only single-window traversal gates before a long soak; never publish captures."""
import hashlib
import http.server
import json
import os
import pathlib
import secrets
import sys
import tempfile
import threading
import time

sys.path.insert(0,str(pathlib.Path(__file__).resolve().parents[1]/'benchmarks'))
import design_compare as dc
import resource_lab as r
from inspector_v04 import inline
from protocol import reserve_bytes, validate_plan
from native import wait

def main():
    if os.name!='nt' or os.environ.get('GITHUB_ACTIONS')!='true' or os.environ.get('RUNNER_ENVIRONMENT')!='github-hosted':
        raise ValueError('disposable hosted Windows only')
    exe=pathlib.Path('target/release/nexora.exe').resolve(strict=True)
    identity=r.fingerprints(exe)
    mem=r.psutil.virtual_memory()
    r.lab.reserve=reserve_bytes(mem.total,mem.available,True); validate_plan(mem.total,[10],True)
    server=http.server.ThreadingHTTPServer(('127.0.0.1',0),dc.Handler);server.hits=set()
    threading.Thread(target=server.serve_forever,daemon=True).start()
    token=str(secrets.randbits(96));profile=pathlib.Path(tempfile.gettempdir())/('NexoraQA-'+token)
    profile.mkdir(exist_ok=False);key=profile.lstat()
    app=None;completed=False;clean=False;stage='launch';cur=0;target=None;checks=0;scrolls=0
    base=f'http://127.0.0.1:{server.server_port}/docs/'
    def emit(**extra):
        print('V04_STRIP '+json.dumps(dict(stage=stage,clicks=checks,scrolls=scrolls,**extra),separators=(',',':')),flush=True)
    try:
        r.lab.guard();r.native.exe=exe;app=r.Browser('--qa='+token)
        assert inline(app)
        r.g.MoveWindow(app.h,0,0,1024,650,True)
        wait(lambda:780<=r.g.GetClientRect(app.h)[2]<=1024,8)
        with tempfile.TemporaryDirectory(prefix='nxb-strip-owned-') as tmp:
            pic=pathlib.Path(tmp)/'owned.png'
            def action(i,total=10):
                return dc.action_ready(app,i,total,base+f'{i:02}',pic)
            def binding():
                # Read native rows from this process. Values can change during WM_SIZE/render;
                # no assumption about order is accepted until every row also has its own title.
                try:m=r.visible_rows(app)
                except ValueError:return None
                if not m or sorted(m)!=list(range(min(m),max(m)+1)):return None
                return m if all((app.text(b)=='Новая вкладка' if i==0 else app.text(b)==f'Design sample {i:02}') for i,b in m.items()) else None
            def scroll(target_index):
                nonlocal scrolls
                for _ in range(12):
                    rows=wait(binding,4)
                    if target_index in rows:return rows
                    before=tuple(sorted(rows));direction=59 if target_index<min(rows) else 60
                    b=app.control(direction)
                    assert r.g.IsWindowVisible(b) and r.g.IsWindowEnabled(b)
                    r.send_bounded(b,r.c.BM_CLICK)
                    def changed():
                        now=binding()
                        return now if now and tuple(sorted(now))!=before else None
                    wait(changed,6)
                    # Moving the strip must not select or navigate another live document.
                    wait(lambda:action(cur),6);scrolls+=1
                raise RuntimeError('bounded row traversal exhausted')
            stage='open-and-paint'
            for i in range(1,11):
                r.lab.guard();app.click(1);app.go(base+f'{i:02}')
                wait(lambda:action(i,i),25);cur=i
            assert server.hits==set(range(1,11))
            stage='measure-banks'
            first=scroll(0);first_width=len(first)
            last=scroll(10)
            assert 2<=first_width<10 and len(last)==first_width and 9 in last
            assert not dc.painted(dc.frame(app,pic),1), 'wrong marker painted'
            emit(first_view=list(sorted(first)),last_view=list(sorted(last)))
            stage='switch'
            # Must select through the actual bound native button, never via a shortcut.
            # Establish the content before, and wait independently for exact caption,
            # URL, title AND unique pair of rendered color bands after *each* click.
            for target in [1,9,2,10,1,10]+[9,10]*8:
                r.lab.guard()
                rows=scroll(target)
                assert target!=cur and action(cur) and not dc.painted(dc.frame(app,pic),target)
                slot=rows[target]
                assert app.text(slot)==f'Design sample {target:02}' and r.visible_rows(app).get(target)==slot
                r.send_bounded(app.control(slot),r.c.BM_CLICK)
                wait(lambda:action(target) and r.row_text(app,target)==f'Design sample {target:02}',15)
                cur=target;checks+=1
            completed=checks==22 and scrolls>=4
            if not completed:raise ValueError('incomplete fixture')
    except Exception as ex:
        # Fixed numeric/boolean diagnostics; never publish a URI or a real title.
        observed=None
        if app:
            try:observed=sorted(r.visible_rows(app))
            except Exception:pass
        emit(status='FAIL',error=type(ex).__name__,expected=target,previous=cur,visible_logical=observed)
    finally:
        try:
            if app:
                app.close()
                clean=app.p.returncode==0 and r.lab.remove_owned_fixture(profile,token,(key.st_dev,key.st_ino))
        finally:server.shutdown();server.server_close()
        ok=completed and clean and identity==r.fingerprints(exe)
        emit(status='PASS' if ok else 'INCOMPLETE',normal_exit_cleanup=clean,**identity)
    if not ok:raise SystemExit(2)
if __name__=='__main__':main()
