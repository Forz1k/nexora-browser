"""One disposable hosted VM, five matched pairs on the same V05 binary.
Actual network request counts and rendered document-generated titles; never a
general ad-filtering or visual frame-latency claim. Only synthetic loopback.
"""
from pathlib import Path
from statistics import median
import argparse, ctypes, hashlib, json, os, secrets, tempfile, time
import psutil
import resource_lab as r
from design_compare import runtime_version, emit, gui_resources
from inspector_v04 import inline
from resource_protocol import safe_sample
from protocol import reserve_bytes
from shield_fixture import fixture

CASES=('off','basic','except','revoke','other')
def state(app):
    if not inline(app) or not r.g.IsWindowVisible(app.control(62)):return None
    t=app.text(62)
    for k in ('Off','Basic'):
        if 'Shield: '+k in t:return k
    return None

def privacy(app,mode=None):
    r.send_bounded(app.h,r.c.WM_COMMAND,364)
    try:
        got=r.lab.checked_wait(lambda:state(app),12)
        if mode and got!=mode:
            if not r.g.IsWindowVisible(app.control(340)):raise ValueError('invisible toggle')
            app.click(340)
            r.lab.checked_wait(lambda:state(app)==mode,12)
        return app.text(62)
    finally:
        r.send_bounded(app.h,r.c.WM_COMMAND,63)
        r.lab.checked_wait(lambda:not r.g.IsWindowVisible(app.control(62)),8)

def counter_delta(a,b):
    return {k:b.get(k,0)-a.get(k,0) for k in a.keys()|b.keys() if b.get(k,0)!=a.get(k,0)}

def trial(exe,f,mode,i):
    ident=r.fingerprints(exe)
    token=str(secrets.randbits(96));profile=Path(tempfile.gettempdir())/('NexoraQA-'+token)
    profile.mkdir(exist_ok=False);key=profile.lstat()
    app=None;row=dict(arm=mode,attempt=i,status='INCOMPLETE',clean=False,unchanged=False,**ident)
    stage='launch'
    try:
        r.lab.guard()
        r.native.exe=exe;app=r.Browser('--qa='+token)
        dpi=ctypes.windll.user32.GetDpiForWindow(app.h)
        r.g.MoveWindow(app.h,0,0,round(1366*dpi/96),round(768*dpi/96),True)
        row.update(dpi=dpi,client_px=list(r.g.GetClientRect(app.h))[2:],launch_visible_ms=app.ms)
        stage='policy'
        a=privacy(app,mode);assert 'Shield: '+mode in a
        start=f.snapshot();ready=[]
        for idx,case in enumerate(CASES,1):
            stage='open-and-dom'
            before=f.snapshot();t=time.monotonic();app.click(1);app.go(f.pages[0]+'/case/'+case)
            target='Shield '+case+(' 1/1/1' if mode=='Off' else ' 1/0/0')
            r.lab.checked_wait(lambda:r.row_text(app,idx)==target,25)
            elapsed=round((time.monotonic()-t)*1000,3)
            observed=counter_delta(before,f.snapshot())
            expected={'documents':1,'useful':1}
            if mode=='Off':expected.update(ad=1,tracker=1)
            if observed!=expected:raise ValueError('wrong actual network result')
            ready.append(elapsed)
        row['server_delta']=counter_delta(start,f.snapshot())
        row['ready_dom_ms']=ready
        row['payload_sha256']=hashlib.sha256(''.join(f.html(c) for c in CASES).encode()).hexdigest()
        stage='native-readback'
        text=privacy(app,mode)
        import re
        m=re.search(r'Blocked:\s*(\d+)',text)
        if not m:raise ValueError('missing actual counter')
        row['blocked']=int(m[1])
        if row['blocked']!=(10 if mode=='Basic' else 0):raise ValueError('counter mismatch')
        stage='resources';row['state']=r.counter(app,False)
        if row['state']['live']!=5 or row['state']['discarded']!=0 or row['state']['protected']!=5:raise ValueError('unmatched protected pages')
        directory=str(profile/'web');row['runtime_version']=runtime_version(app.p.pid,directory)
        if not row['runtime_version']:raise ValueError('unknown runtime')
        meas=r.lab.measure(app.p.pid,duration=6,profile=directory)
        row.update(samples=[safe_sample(s) for s in meas['samples']],cpu_norm=meas['cpu_percent_of_all_threads'],
                   churn=meas['process_churn'],shell=gui_resources(app.p.pid))
        row['status']='OK'
    except Exception as e:
        row.update(stage=stage,error=type(e).__name__)
    finally:
        try:
            if app:app.close()
            row['clean']=(app is None or app.p.returncode==0) and r.lab.remove_owned_fixture(profile,token,(key.st_dev,key.st_ino))
        except Exception:pass
        row['unchanged']=ident==r.fingerprints(exe)
    return row

def analyze(rows):
    if len(rows)!=10 or any(x['status']!='OK' or not x['clean'] or not x['unchanged'] for x in rows):raise ValueError('incomplete trials')
    arms={(x['attempt'],x['arm']):x for x in rows}
    if set(arms)!={(i,k) for i in range(5) for k in ('Off','Basic')}:raise ValueError('wrong trial identity')
    if len({(x['exe_sha256'],x['beside_loader_sha256'],x['payload_sha256'],tuple(x['client_px']),x['dpi'],x['runtime_version']) for x in rows})!=1:raise ValueError('unmatched arms')
    for x in rows:
        expect={'documents':5,'useful':5}
        if x['arm']=='Off':expect.update(ad=5,tracker=5)
        if x['server_delta']!=expect or x['blocked']!=(0 if x['arm']=='Off' else 10):raise ValueError('network/counter mismatch')
        if len(x['ready_dom_ms'])!=5 or len(x['samples'])<3 or any(s['missing'] for s in x['samples']):raise ValueError('partial measurements')
        if x['samples'][-1]['elapsed_ms']-x['samples'][0]['elapsed_ms']<3900:raise ValueError('short trial')
    out={'pairs':5,'status':'PASS','scope':'five fresh synthetic protected documents, one candidate, one VM',
         'actual_avoided_requests_per_basic_trial':10,'commit_overhead_budget_mib':32,'metrics':{}}
    for metric in ('uss','private_commit'):
        val={k:[median(s[metric] for s in arms[i,k]['samples'])/2**20 for i in range(5)] for k in ('Off','Basic')}
        out['metrics'][metric+'_MiB']={'off_median':median(val['Off']),'on_median':median(val['Basic']),
            'paired_delta_median':median(b-a for a,b in zip(val['Off'],val['Basic']))}
    if out['metrics']['private_commit_MiB']['paired_delta_median']>32:out['status']='FAIL'
    for k in ('Off','Basic'):
        out['metrics'][k+'_dom_ready_median_ms']=median(v for i in range(5) for v in arms[i,k]['ready_dom_ms'])
        vals=[arms[i,k]['cpu_norm'] for i in range(5)]
        out['metrics'][k+'_cpu_pct_all_threads']=median(vals) if all(v is not None for v in vals) else None
    return out

def main():
    if os.name!='nt' or os.getenv('RUNNER_ENVIRONMENT')!='github-hosted' or os.getenv('GITHUB_ACTIONS')!='true':raise RuntimeError('hosted only')
    exe=Path('target/release/nexora.exe').resolve(strict=True)
    mem=psutil.virtual_memory();r.lab.reserve=reserve_bytes(mem.total,mem.available,True)
    os.environ['NEXORA_SETTLE_SECONDS']='2'
    rows=[]
    with fixture() as f:
        for i in range(5):
            for mode in ('Off','Basic') if i%2==0 else ('Basic','Off'):
                row=trial(exe,f,mode,i);rows.append(row);emit('SHIELD_OVERHEAD_RAW',row)
                if row['status']!='OK' or not row['clean'] or not row['unchanged']:raise SystemExit(2)
    result=analyze(rows);emit('SHIELD_OVERHEAD_RESULT',result)
    if result['status']!='PASS':raise SystemExit(2)
if __name__=='__main__':main()
