"""Portable, allowlisted v0.3 synthetic measurements. Refuses incomplete comparisons."""
from collections import defaultdict
from statistics import median
import json
import math
import sys
import re

ARMS = ("v02_http", "v03_http_balanced", "v03_http_office", "v03_reader_balanced", "v03_reader_office")
SAMPLE_FIELDS = ("elapsed_ms", "uss", "private_commit", "cpu_s", "read_bytes", "write_bytes",
                 "system_available", "system_commit", "system_commit_limit", "processes", "missing")
BASE = dict(campaign="V03_HOSTED_SYNTHETIC_1", unit="bytes_unless_named")
PREFIX = "RESOURCE_V03 "
def rotation(n):
    k = n % len(ARMS)
    return list(ARMS[k:] + ARMS[:k])

def safe_sample(s):
    """No PID, creation time, URL, process arguments, identifiers or paths leave the trial."""
    valid = not s["missing"]
    def metric(name):
        return s[name] if valid else None
    return dict(elapsed_ms=round(s["elapsed"]*1000), uss=metric("private_ws"),
                private_commit=metric("private_bytes"), cpu_s=metric("cpu"),
                read_bytes=metric("read"), write_bytes=metric("write"),
                system_available=s["available"], system_commit=s["system_commit"],
                system_commit_limit=s["commit_limit"], processes=s["count"], missing=s["missing"])

def compact_counts(body, old=False):
    if old:
        m = re.search(r"Контроллеры\s+(\d+)\s+•\s+Сон\s+(\d+)", body)
        if not m: raise ValueError("Missing v0.2 native counter")
        live, asleep = map(int, m.groups())
        return dict(live=live, suspended=asleep, discarded=None, safe=None, protected=None,
                    warm_limit=None, reclaims=None)
    keys = ("live", "suspended", "discarded", "safe", "protected", "warm_limit", "reclaims")
    m = re.search(r'V03\s+' + r'\s*;\s*'.join(k+r'=(\d+)' for k in keys), body)
    if not m: raise ValueError("Missing v0.3 native counters")
    return dict(zip(keys, map(int,m.groups())))

def _valid(row):
    if row["arm"] not in ARMS or row["n"] not in (3,5,10) or row["attempt"] not in range(5):
        raise ValueError("Unknown trial identity")
    if row["result"] != "OK":
        return False
    for k in ("exe_sha256","payload_sha256"):
        if not re.fullmatch(r"[a-f0-9]{64}",row.get(k,"")):return False
    if row.get("beside_loader_sha256") is not None and not re.fullmatch(r"[a-f0-9]{64}",row["beside_loader_sha256"]):
        return False
    if row["painted"] != row["n"] or len(row["ready_ms"]) != row["n"]: return False
    if len(row["switches"]) != 6 or not all(type(v.get("was_discarded")) is bool and
             type(v.get("ms")) in (int,float) and math.isfinite(v["ms"]) and v["ms"] >= 0 for v in row["switches"]):
        return False
    if not row.get("normal_exit_cleanup") or not row.get("binary_unchanged"): return False
    samples = row["samples"]
    if len(samples) < 3 or samples[-1]["elapsed_ms"] - samples[0]["elapsed_ms"] < 3990: return False
    if any(set(s) != set(SAMPLE_FIELDS) or s["missing"] or
           not all(type(v) in (float,int) and math.isfinite(v) and v>=0 for v in s.values()) for s in samples):
        return False
    if any(b["elapsed_ms"]<=a["elapsed_ms"] for a,b in zip(samples,samples[1:])): return False
    if any(s["uss"]<=0 or s["private_commit"]<=0 or s["processes"]<1 for s in samples):return False
    if row["before_counts"] != row["after_counts"]: return False
    c = row["after_counts"]
    if row['arm'] == 'v03_reader_office':
        # Include the irreducible visible page; n is materialized pages initially, not alive at steady state.
        if c["live"] + c["discarded"] != row["n"]: return False
        if c["live"] < 1 or c["suspended"] != 0: return False
    elif c['live'] != row['n'] or c['discarded'] not in (0,None):
        return False
    return True

def analyze(rows, expected_counts=None, strict=True):
    buckets = defaultdict(dict)
    for r in rows:
        key=(r['n'],r['arm'])
        if r['attempt'] in buckets[key]: raise ValueError("Duplicate attempt")
        if not _valid(r):
            if strict: raise ValueError("Incomplete trial for "+str(key))
            continue
        buckets[key][r['attempt']] = r
    result=[]
    for n in (expected_counts or sorted(set(k[0] for k in buckets))):
        local=[r for arm in ARMS for r in buckets[n,arm].values()]
        if local:
            if len({r["payload_sha256"] for r in local})!=1: raise ValueError("Non-equivalent payload")
            for old in [True,False]:
                group={(r["exe_sha256"],r.get("beside_loader_sha256")) for r in local if (r["arm"]=="v02_http")==old}
                if len(group)>1:raise ValueError("Binary changed between matched repeats")
        for arm in ARMS:
            block=buckets[n,arm]
            if set(block)!=set(range(5)):
                if strict: raise ValueError("Five matched independent repeats required")
                continue
            def values(k):return [median([s[k] for s in r["samples"]]) for r in block.values()]
            ws=values('uss'); commit=values('private_commit')
            cpu=[r['cpu_norm'] for r in block.values() if r['cpu_norm'] is not None]
            def timing(cold):
                v=sorted(e["ms"] for r in block.values() for e in r["switches"] if e["was_discarded"]==cold)
                if not v:return {"n":0}
                return {"n":len(v),"p50_ms":median(v),"p95_ms":v[math.ceil(.95*len(v))-1],
                        "sparse_p95":len(v)<30}
            result.append(dict(n=n,arm=arm,repeats=5,uss_median_mib=round(median(ws)/2**20,3),
                         warm_action_to_paint=timing(False), reload_action_to_paint=timing(True),
                         uss_range_mib=[round(min(ws)/2**20,3),round(max(ws)/2**20,3)],
                         private_commit_median_mib=round(median(commit)/2**20,3),
                         median_cpu_all_threads=median(cpu) if cpu else None,cpu_valid_n=len(cpu),
                         live_range=[min(r['after_counts']['live'] for r in block.values()),
                                     max(r['after_counts']['live'] for r in block.values())],
                         discarded_per_trial=[block[i]['after_counts']['discarded'] for i in range(5)]))
        if (n,ARMS[-1]) in buckets and (n,ARMS[-2]) in buckets:
            a,b=buckets[n,ARMS[-2]],buckets[n,ARMS[-1]]
            if set(a)==set(b)==set(range(5)):
                effects=[100*(1-median(s['uss'] for s in b[i]['samples'])/
                                   median(s['uss'] for s in a[i]['samples'])) for i in range(5)]
                warm_a=[e["ms"] for r in a.values() for e in r["switches"] if not e["was_discarded"]]
                warm_b=[e["ms"] for r in b.values() for e in r["switches"] if not e["was_discarded"]]
                warm_limit=median(warm_a)+max(50,.2*median(warm_a)) if warm_a else None
                cpu_deltas=[b[i]["cpu_norm"]-a[i]["cpu_norm"] for i in range(5)
                            if b[i]["cpu_norm"] is not None and a[i]["cpu_norm"] is not None]
                result.append(dict(n=n,comparison="reader_office_vs_reader_balanced",paired_pct=effects,
                                   median_paired_pct=median(effects),sparse_p95=True,
                                   median_memory_goal_observed=median(effects)>=20,
                                   all_five_positive=all(x>0 for x in effects),
                                   software_policy_goal_met=all(r["after_counts"]["discarded"]>=
                                     max(0,n-1-r["after_counts"]["warm_limit"]) for r in b.values()),
                                   warm_delay_budget_ms=warm_limit,
                                   warm_delay_within_budget=(median(warm_b)<=warm_limit)
                                   if warm_limit and warm_b else None,
                                   idle_cpu_delta_pp=median(cpu_deltas) if cpu_deltas else None,
                                   idle_cpu_within_budget=(median(cpu_deltas)<=1)
                                   if len(cpu_deltas)==5 else None))
    return result

if __name__=="__main__":
    with open(sys.argv[1],encoding="utf-8") as f:
        rows=[json.loads(line) for line in f if line.strip()]
    print(json.dumps(analyze(rows,strict=True),indent=2))
