"""A clean guest restart with 30/100 links, not 100 live controllers. Never navigate these links."""
import json, os, pathlib, secrets, sys, tempfile
import psutil
from native import Browser,c,g,send_bounded,wait
from inspector_v04 import inspector

def main():
    if os.name!='nt' or os.getenv('GITHUB_ACTIONS')!='true' or os.getenv('RUNNER_ENVIRONMENT')!='github-hosted':
        raise ValueError('hosted only')
    sys.path.insert(0,str(pathlib.Path(__file__).resolve().parents[1]/'benchmarks'))
    import run as lab
    for n in (30,100):
        token=str(secrets.randbits(96));p=pathlib.Path(tempfile.gettempdir())/('NexoraQA-'+token)
        p.mkdir(exist_ok=False);key=p.lstat();app=None;good=False;stage='launch'
        try:
            # One selected empty Home plus real, sanitized lazy URLs. .invalid names must never materialize.
            (p/'session.json').write_text(json.dumps({'version':2,'active':0,'urls':['']+
            [f'https://example.invalid/synthetic/{i:03}' for i in range(1,n)],'office':False,'pinned':[False]*n}),encoding='utf-8')
            app=Browser('--qa='+token)
            proc=psutil.Process(app.p.pid)
            if proc.children(recursive=True):raise ValueError('unrequested renderer')
            stage='open-list';send_bounded(app.h,c.WM_COMMAND,50)
            lst=app.control(64)
            wait(lambda:g.IsWindowVisible(lst) and send_bounded(lst,c.LB_GETCOUNT)==n)
            stage='filter-native-list'
            search=app.control(61);send_bounded(search,c.WM_SETTEXT,0,'/007')
            wait(lambda:send_bounded(lst,c.LB_GETCOUNT)==1)
            send_bounded(search,c.WM_SETTEXT,0,'NO_MATCH_SYNTHETIC_99')
            wait(lambda:send_bounded(lst,c.LB_GETCOUNT)==0)
            send_bounded(search,c.WM_SETTEXT,0,'')
            wait(lambda:send_bounded(lst,c.LB_GETCOUNT)==n)
            send_bounded(lst,c.LB_SETTOPINDEX,n-4);wait(lambda:send_bounded(lst,c.LB_GETTOPINDEX)>0)
            send_bounded(app.h,c.WM_COMMAND,63)
            stage='live-count'
            with inspector(app) as data:
                if 'V03 live=0;' not in data: raise ValueError('lazy tabs materialized')
            if proc.children(recursive=True):raise ValueError('unrequested engine')
            app.close();good=app.p.returncode==0
        except Exception as e:
            print('LAZY_V04 '+json.dumps(dict(n=n,status='FAIL',stage=stage,error=type(e).__name__)),flush=True)
        finally:
            if app and app.p.poll() is None:app.close()
            clean=lab.remove_owned_fixture(p,token,(key.st_dev,key.st_ino))
        print('LAZY_V04 '+json.dumps(dict(n=n,status='PASS' if good and clean else 'FAIL',owned_cleanup=clean)),flush=True)
        if not (good and clean):raise SystemExit(2)
if __name__=='__main__':main()
