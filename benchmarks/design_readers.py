"""One cohort of matched V0.4 immutable-reader and ordinary-page arms. Never an arbitrary-site saving claim."""
import json, os, pathlib, psutil, tempfile
import resource_lab as r
from resource_protocol import analyze
from protocol import reserve_bytes

def emit(k,row):print(k+' '+json.dumps(row,separators=(',',':'),allow_nan=False),flush=True)

def main():
    if os.name!='nt' or os.getenv('RUNNER_ENVIRONMENT')!='github-hosted' or os.getenv('GITHUB_ACTIONS')!='true':
        raise ValueError('hosted only')
    p=pathlib.Path('target/release/nexora.exe').resolve(strict=True)
    mem=psutil.virtual_memory();r.lab.reserve=reserve_bytes(mem.total,mem.available,True)
    os.environ['NEXORA_SETTLE_SECONDS']='2'
    arms=['v03_http_balanced','v03_http_office','v03_reader_balanced','v03_reader_office']
    # Underlying shared v03 trial API uses legacy arm keys: source/exe hash determines candidate.
    rows=[]
    for i in range(5):
        for arm in arms[i%4:]+arms[:i%4]:
            row=r.trial(5,i,arm,p,p);rows.append(row);emit('V04_READER_RAW',row)
            if row['result']!='OK':raise SystemExit(2)
    result=analyze(rows,[5],strict=False)
    effect=[v for v in result if 'comparison' in v]
    if len(result)!=5 or len(effect)!=1 or len(effect[0]['paired_pct'])!=5:
        raise ValueError('insufficient matched stable coverage')
    emit('V04_READER_RESULT',result)
    if not effect[0]['median_memory_goal_observed']:
        print('V04_TARGET_20PCT_NOT_MET: keep ordinary HTTP separate; do not infer general web savings',flush=True)
    if not effect[0]['software_policy_goal_met']:raise SystemExit(2)

if __name__=='__main__':main()
