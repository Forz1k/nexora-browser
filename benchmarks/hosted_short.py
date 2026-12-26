"""Public hosted VM: four aggregate synthetic scenarios, no raw machine data export."""
import json
import os
import pathlib
import subprocess
import sys
import tempfile
from statistics import median

def run():
    path = pathlib.Path("qa/samples.jsonl")
    if path.exists():
        raise RuntimeError("Fresh hosted workspace required")
    # Alternate which mode starts each pair. A new named disposable profile for every launch.
    for i in range(5):
        for mode in (["Balanced", "Office Lite"] if i%2==0 else ["Office Lite", "Balanced"]):
            env = dict(os.environ, FIRST_RUN=str(i))
            with tempfile.TemporaryFile() as child_log:
                rr = subprocess.run([sys.executable, "benchmarks/run.py", mode, str(i+1), "0", "1",
                                     "--low-end"],env=env,stdout=child_log,stderr=child_log,timeout=145)
            if rr.returncode:
                state = "BLOCKED_NO_RECORDED_RESULT"
                if path.exists():
                    row = json.loads(path.read_text(encoding="utf-8").splitlines()[-1])
                    if row.get("run")==i and row.get("app")==mode:
                        state = row.get("result","BLOCKED_NO_RECORDED_RESULT")
                print("Short benchmark stopped:",state,"exit",rr.returncode,flush=True)
                raise SystemExit(1)
    rows=[json.loads(i) for i in path.read_text(encoding="utf-8").splitlines()]
    if len(rows)!=20:raise RuntimeError("Unexpected trial count")
    for mode in ["Balanced","Office Lite"]:
        for n in (0,1):
            block=[r for r in rows if r["app"]==mode and r["tabs"]==n]
            if {r["run"] for r in block}!=set(range(5)) or any(
                r["result"] != ("OK_DOM_MARKER" if n else "OK_NATIVE_SHELL")
                or r["pages_ready"]!=n or r["last"]["missing"] or not r["private_ws_summary"]["n"]
                or not r["private_commit_summary"]["n"] for r in block):
                raise RuntimeError("Missing or incomplete synthetic trials")
            ws=[r["private_ws_summary"]["median"]/2**20 for r in block]
            com=[r["private_commit_summary"]["median"]/2**20 for r in block]
            cpu=[r["cpu_percent_of_all_threads"] for r in block if r["cpu_percent_of_all_threads"] is not None]
            print("HOSTED_SYNTHETIC",json.dumps(dict(mode=mode,tabs=n,trials=len(block),
                median_private_ws_mib=round(median(ws),2), range_private_ws_mib=[round(min(ws),2),round(max(ws),2)],
                median_private_commit_mib=round(median(com),2),
                cpu_valid_n=len(cpu),median_cpu_percent_all_threads=round(median(cpu),4) if cpu else None,
                sparse_p95=True, attribution="tree_plus_owned_profile_partial_possible",
                settle_s=block[0]["settle"],steady_s=round(min(r["seconds"] for r in block),2))))
if __name__=="__main__":
    run()
