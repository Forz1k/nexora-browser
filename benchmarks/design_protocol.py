"""Predeclared V0.4 matched regression gates; numerical evidence, not visual or low-end acceptance."""
import math
from statistics import median

MIB = 2**20

def gates(rows, n, *, v05=False):
    if n not in (0,1,3,5,10) or len(rows) != 10:
        raise ValueError('incomplete campaign')
    groups = {}
    identity = {}
    for r in rows:
        key = (r['attempt'], r['arm'])
        if r['n'] != n or r['status'] != 'OK' or key in groups or not r['clean'] or not r['unchanged']:
            raise ValueError('bad trial or duplicated slot')
        if r['state']['live']!=n or r['state']['discarded']!=0 or r['state']['protected']!=n:
            raise ValueError('non-equivalent controller count or protected data')
        if r['checks'] != n or len(r['switch_ms']) != (6 if n>=3 else 0):
            raise ValueError('missing actual page/switch evidence')
        groups[key] = r
        ID = (r['exe_sha256'],r['beside_loader_sha256'])
        if identity.setdefault(r['arm'],ID)!=ID:
            raise ValueError('floating binary identity')
    if set(groups)!={(i,a) for i in range(5) for a in ('base','candidate')} or identity['base']==identity['candidate']:
        raise ValueError('missing or identical builds')
    if len({(r['payload_sha256'],tuple(r['client_px']),r['dpi'],r['mode']) for r in rows})!=1:
        raise ValueError('unmatched payload/layout/mode')
    if v05:
        # Require explicit readback of native Shield state, not assumed default.
        if any(r.get('shield_state') != ('OFF' if r['arm']=='candidate' else 'NOT_IMPLEMENTED') for r in rows):
            raise ValueError('unverified Shield Off baseline')
        if n and (any(not r.get('runtime_version') for r in rows) or len({r['runtime_version'] for r in rows})!=1):
            raise ValueError('unverified or unmatched runtime')
        if any(r.get('profile_scope')!='fresh_guest' for r in rows):
            raise ValueError('unmatched profile scope')
    out = {'n':n,'status':'PASS','pairs':5,'gates':{},'protocol': 'V05_OFF' if v05 else 'V04'}
    def add(k,b,v,head):
        if not all(isinstance(x,(int,float)) and math.isfinite(x) and x>=0 for x in (b,v,head)):
            raise ValueError('invalid metric')
        ok = v <= b+head
        out['gates'][k] = {'base':round(b,3),'candidate':round(v,3),'headroom':round(head,3),'pass':ok}
        if not ok: out['status']='FAIL'
    def measurements(arm,k,section):
        vals=[]
        for i in range(5):
            samples=groups[i,arm][section]
            if len(samples)<3 or samples[-1]['elapsed_ms']-samples[0]['elapsed_ms']<3900 or any(s['missing'] or s[k] is None for s in samples):
                raise ValueError('partial process coverage')
            vals.append(median(s[k] for s in samples)/MIB)
        return median(vals)
    def mem(k,section,min_mb,frac):
        b=measurements('base',k,section);v=measurements('candidate',k,section)
        add(section+'_'+k+'_MiB',b,v,max(min_mb,b*frac))
    if n==0:
        for section in ('steady','panel'):
            for k in ('uss','private_commit'): mem(k,section,5,0) if v05 else mem(k,section,10,.2)
    if (v05 and n>0) or n in (5,10): mem('private_commit','steady',20 if v05 else 25,.10)
    if n>=3:
        def times(arm):
            return sorted(x for i in range(5) for x in groups[i,arm]['switch_ms'])
        b,v=times('base'),times('candidate')
        for q,func,floor,percent in (('p50',median,50,.2),('p95',lambda t:t[math.ceil(.95*len(t))-1],50 if v05 else 100,.2 if v05 else .25)):
            add('warm_'+q+'_ms',func(b),func(v),max(floor,percent*func(b)))
    c=[[groups[i,a]['cpu_norm'] for i in range(5)] for a in ('base','candidate')]
    if any(v is None for arm in c for v in arm):
        out['gates']['cpu_pct_all_threads']={'pass':None,'reason':'counter coverage/churn'}
        if out['status']=='PASS':out['status']='INCONCLUSIVE'
    else:add('cpu_pct_all_threads',median(c[0]),median(c[1]),.25 if v05 and n==0 else 1.)
    return out
