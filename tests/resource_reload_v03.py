"""Measure ONLY real re-creation of automatically discarded immutable readers.

Five clean synthetic profiles, six observed cold clicks/profile. A native Home
surface without the markers precedes every click; no stale prior-card paint can
satisfy the oracle. The stopwatch covers the click, selected-title check, ready
native control and both rendered swatches. This is not a bare navigation timer.
"""
from pathlib import Path
import json
import math
import os
import secrets
import sys
import subprocess
from statistics import median
import tempfile
import time

import psutil
sys.path.insert(0,str(Path(__file__).resolve().parents[1] / "benchmarks"))
import resource_lab as r
from protocol import reserve_bytes


def record(row):
    print("V03_COLD_RELOAD " + json.dumps(row, separators=(",", ":"), allow_nan=False), flush=True)


def trial(exe, expected, attempt):
    token = str(secrets.randbits(96))
    path = Path(tempfile.gettempdir()) / ("NexoraQA-" + token)
    path.mkdir(exist_ok=False)
    ident = (path.lstat().st_dev, path.lstat().st_ino)
    app = None
    stage = "start"
    result = dict(attempt=attempt, exe_sha256=expected["exe_sha256"],
                  elapsed_ms=[], result="INCOMPLETE", normal_exit_cleanup=False)
    try:
        r.lab.guard()
        if r.fingerprints(exe) != expected:
            raise RuntimeError("Prelaunch binary mismatch")
        r.native.exe = exe
        app = r.Browser("--qa=" + token)
        app.click(6)
        assert app.text(6) == "Office Lite"
        with tempfile.TemporaryDirectory(prefix="nxb-reload-frame-") as tmp:
            shot = Path(tmp) / "owned.png"
            # Home + five cards; the adaptive strip can recycle slots at a narrow viewport.
            for idx in range(1, 6):
                stage = "open_readers"
                r.send_bounded(app.h, r.c.WM_COMMAND, 32)
                r.lab.checked_wait(lambda: r.nav_ready(app, idx, idx, shot), 25)
            for cycle in range(6):
                stage = "unpainted_native_home"
                r.click_row(app,0)
                r.lab.checked_wait(lambda: r.caption(app, 0, 5) and app.text(14) == ""
                                    and not r.painted(app, shot), 20)
                stage = "await_actual_auto_discard"
                # Rotate which cold label to select (no manual discard, no
                # scheduler override or device memory pressure injection).
                def observed():
                    for offset in range(5):
                        i = 1 + ((cycle + offset) % 5)
                        if app.text(r.seek_row(app,i)).startswith("↥ "):
                            return i
                    return None
                idx = r.lab.checked_wait(observed, 28)
                stage = "check_native_counts"
                counts = r.counter(app, False)
                if counts["discarded"] < 1 or counts["live"] + counts["discarded"] != 5:
                    raise RuntimeError("Native controller and discarded counts disagree")
                # Modal stats is closed before timing; the negative Home is
                # checked again so a stale surface cannot satisfy cold paint.
                if not (app.text(r.seek_row(app,idx)).startswith("↥ ") and r.caption(app, 0, 5)
                        and not r.painted(app, shot)):
                    raise RuntimeError("No longer cold just before click")
                stage = "cold_action_to_paint"
                t = time.monotonic()
                r.click_row(app,idx)
                r.lab.checked_wait(lambda: r.nav_ready(app, idx, 5, shot), 25)
                ms = round(1000*(time.monotonic()-t), 2)
                result["elapsed_ms"].append(ms)
                record(dict(event="cold_painted", attempt=attempt, cycle=cycle,
                            logical_fixture_slot=idx, pre_click_counts=counts, elapsed_ms=ms))
        result["result"] = "COMPLETE"
    except Exception as ex:
        result.update(result="BLOCKED", stage=stage, error=type(ex).__name__)
    finally:
        try:
            if app:
                app.close()
                result["normal_exit_cleanup"] = app.p.returncode == 0 and r.lab.remove_owned_fixture(path, token, ident)
            elif not any(path.iterdir()):
                result["normal_exit_cleanup"] = r.lab.remove_owned_fixture(path, token, ident)
        except Exception:
            pass
        result["binary_unchanged"] = r.fingerprints(exe) == expected
        if not (result["normal_exit_cleanup"] and result["binary_unchanged"]):
            result["result"] = "FAILED_CLEANUP_OR_HASH"
        record(result)
    return result


def main():
    if not (os.name == "nt" and os.getenv("GITHUB_ACTIONS") == "true"
            and os.getenv("RUNNER_ENVIRONMENT") == "github-hosted"):
        raise SystemExit("NOT_RUN: disposable hosted Windows only")
    mem = psutil.virtual_memory()
    r.lab.reserve = reserve_bytes(mem.total, mem.available, True)
    exe = Path("target/release/nexora.exe").resolve(strict=True)
    identity = r.fingerprints(exe)
    record(dict(event="source", head=subprocess.check_output(
        ["git","rev-parse","HEAD"],text=True).strip(), tree=subprocess.check_output(
        ["git","rev-parse","HEAD^{tree}"],text=True).strip(), **identity))
    values = []
    for attempt in range(5):
        row = trial(exe, identity, attempt)
        if row["result"] != "COMPLETE" or len(row["elapsed_ms"]) != 6:
            raise SystemExit(2)
        values.extend(row["elapsed_ms"])
    ordered = sorted(values)
    record(dict(status="COMPLETE", n=len(values), profiles=5, p50_ms=median(ordered),
                p95_ms=ordered[math.ceil(.95*len(ordered))-1], exe_sha256=identity["exe_sha256"]))


if __name__ == "__main__":
    main()
