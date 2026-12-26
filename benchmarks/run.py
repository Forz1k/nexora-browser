"""Run from the repository root on Windows in an interactive test desktop."""

import ctypes
import argparse
import platform
import secrets
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import time

import psutil

import fixture
from protocol import GIB, MIB, PressureStop, check_pressure, delta_cpu, reserve_bytes, validate_plan, summary

sys.path.insert(0, "tests")
import server
from native import Browser, c, g, visible, wait

out = pathlib.Path("qa")
out.mkdir(exist_ok=True)
reserve = 3 * GIB


class Performance(ctypes.Structure):
    _fields_ = (
        [("cb", ctypes.c_ulong)]
        + [
            (s, ctypes.c_size_t)
            for s in [
                "commit",
                "limit",
                "peak",
                "total",
                "free",
                "cache",
                "kernel",
                "paged",
                "nonpaged",
                "pagesize",
            ]
        ]
        + [(s, ctypes.c_ulong) for s in ["handles", "processes", "threads"]]
    )


def baseline():
    info = Performance()
    assert ctypes.windll.psapi.GetPerformanceInfo(
        ctypes.byref(info), ctypes.sizeof(info)
    )
    return {
        "system_commit": info.commit * info.pagesize,
        "free": info.free * info.pagesize,
        "commit_limit": info.limit * info.pagesize,
        "available": psutil.virtual_memory().available,
    }


def guard():
    current = baseline()
    check_pressure(current["available"], reserve, current["system_commit"], current["commit_limit"])


def group(pid, profile=None):
    root = psutil.Process(pid)
    items = {p.pid: p for p in [root] + root.children(recursive=True)}
    # Match the exact temporary user-data-dir, never a partial browser name.
    # A detached/shared process without this argument may remain unaccounted for.
    if profile:
        needle = os.path.normcase(os.path.abspath(profile))
        for p in psutil.process_iter(["cmdline", "pid"]):
            try:
                cmd = p.info["cmdline"] or []
                if any(os.path.normcase(os.path.abspath(a.split("=", 1)[1])) == needle
                       for a in cmd if a.lower().startswith("--user-data-dir=")):
                    items[p.pid] = p
                    for child in p.children(recursive=True):
                        items[child.pid] = child
            except (psutil.Error, OSError, ValueError):
                continue
    return list(items.values())


def sample(pid, profile=None):
    items = group(pid, profile)
    row = dict(count=len(items), missing=0, identities=[], private_ws=0,
               private_bytes=0, read=0, write=0, total_page_faults=0, cpu=0,
               attribution="tree_plus_exact_qa_profile" if profile else "tree_only",
               coverage="PARTIAL_POSSIBLE_UNATTRIBUTED_SHARED_OR_DETACHED",
               hard_faults=None, **baseline())
    for p in items:
        try:
            identity = [p.pid, p.create_time()]
            mem = p.memory_full_info()
            io = p.io_counters()
            cpu = p.cpu_times()
            if not p.is_running():
                raise psutil.NoSuchProcess(p.pid)
            row["identities"].append(identity)
            row["private_ws"] += mem.uss
            row["private_bytes"] += mem.private
            row["read"] += io.read_bytes
            row["write"] += io.write_bytes
            row["total_page_faults"] += mem.num_page_faults
            row["cpu"] += cpu.user + cpu.system
        except (psutil.Error, AttributeError):
            row["missing"] += 1
    row["identities"].sort()
    if row["missing"]:
        row["coverage"] = "INCOMPLETE_MISSING_COUNTERS"
    return row


def checked_wait(check, timeout=20):
    def poll():
        guard()
        return check()
    return wait(poll, timeout)


def guarded_sleep(seconds):
    until = time.monotonic() + seconds
    while time.monotonic() < until:
        guard()
        time.sleep(min(.5, max(0, until-time.monotonic())))


def measure(pid, duration=None, profile=None):
    settle = float(os.environ.get("NEXORA_SETTLE_SECONDS", "5"))
    duration = float(os.environ.get("NEXORA_STEADY_SECONDS", "15")) if duration is None else duration
    if settle < 0 or duration < 2:
        raise ValueError("Invalid sample interval")
    guarded_sleep(settle)
    begin = time.monotonic()
    samples = []
    while True:
        guard()
        elapsed = time.monotonic() - begin
        samples.append(dict(sample(pid, profile), elapsed=elapsed))
        if elapsed >= duration:
            break
        guarded_sleep(min(2, duration-elapsed))
    a,b = samples[0],samples[-1]
    seconds = b["elapsed"]-a["elapsed"]
    same = all(r["identities"] == a["identities"] and not r["missing"] for r in samples)
    return {"settle": settle, "first": a, "last": b, "seconds": seconds,
            "samples": samples, "cpu_percent_of_all_threads": delta_cpu(a,b,seconds,psutil.cpu_count()) if same else None,
            "private_ws_summary": summary([r["private_ws"] for r in samples if not r["missing"]]),
            "private_commit_summary": summary([r["private_bytes"] for r in samples if not r["missing"]]),
            "process_churn": not same}


def ready(s, page):
    return any(p == "/ready"+str(page) for p,_ in s.hits)


def ready_count(s):
    return len({p for p,_ in s.hits if p.startswith("/ready")})


def record(file, row):
    print(
        row["app"],
        row.get("tabs"),
        row.get("run"),
        row.get("result", "OK"),
        round(row["last"]["private_ws"] / MIB, 1) if "last" in row else None,
        row.get("last", {}).get("missing"),
        flush=True,
    )
    with (out / file).open("a", encoding="utf-8") as f:
        f.write(json.dumps(row) + "\n")


def remove_owned_fixture(path, token, identity):
    # The named numeric QA profile persists by design. Only the harness that
    # exclusively created this exact directory may try to remove it. Python's
    # Windows rmtree does not follow directory junction targets (3.8+).
    import shutil
    import stat
    parent = pathlib.Path(tempfile.gettempdir())
    if not token.isascii() or not token.isdigit() or path.parent != parent or path.name != "NexoraQA-"+token:
        return False
    for _ in range(12):
        try:
            current=path.lstat()
            if stat.S_ISLNK(current.st_mode) or getattr(current,"st_file_attributes",0)&0x400 or (current.st_dev,current.st_ino)!=identity:
                return False
            for root, dirs, files in os.walk(path,followlinks=False):
                for name in dirs+files:
                    meta=(pathlib.Path(root)/name).lstat()
                    if stat.S_ISLNK(meta.st_mode) or getattr(meta,"st_file_attributes",0)&0x400:
                        return False
            shutil.rmtree(path)
            return True
        except OSError:
            time.sleep(.25)
    return False


def native_trials(mode, n, r):
    s, url = fixture.start()
    base = baseline()
    token = str(secrets.randbits(96))
    path = pathlib.Path(tempfile.gettempdir()) / ("NexoraQA-" + token)
    path.mkdir(exist_ok=False)
    original=path.lstat()
    identity=(original.st_dev,original.st_ino)
    a = None
    row = {"app": mode, "tabs": n, "run": r, "before": base,
           "scenario": "native_start" if n == 0 else "sequential_open", "profile": "fresh"}
    try:
        guard()
        a = Browser("--qa="+token)
        row["visible_ms"] = a.ms
        if mode == "Office Lite":
            a.click(6)
            assert a.text(6) == "Office Lite"
        start = time.monotonic()
        row["page_ready_ms"] = []
        for i in range(n):
            guard()
            t = time.monotonic()
            if i:
                a.click(1)
            a.go(url + "/page" + str(i))
            checked_wait(lambda i=i: ready(s,i), 20)
            checked_wait(
                lambda i=i: (
                    a.text(4) == "Обновить"
                    and a.text(100 + i % 6) == "Nexora page" + str(i)
                ),
                20,
            )
            row["page_ready_ms"].append(round(1000*(time.monotonic()-t),2))
        row["load_ms"] = round((time.monotonic() - start) * 1000, 2)
        row.update(measure(a.p.pid, profile=str(path / "web")))
        row["pages_ready"] = ready_count(s)
        row["result"] = "OK_DOM_MARKER" if n else "OK_NATIVE_SHELL"
        record("samples.jsonl", row)
    except PressureStop:
        record("samples.jsonl", dict(row, result="ABORTED_RESOURCE_PRESSURE", pages_ready=ready_count(s)))
        raise
    except Exception as ex:
        record("samples.jsonl", dict(row, result="BLOCKED_"+type(ex).__name__, pages_ready=ready_count(s)))
        raise
    finally:
        try:
            if a:
                a.close()
                if a.p.returncode != 0 or not remove_owned_fixture(path, token, identity):
                    raise RuntimeError("QA fixture cleanup not verified; retained owned test remnants")
            elif any(path.iterdir()) or not remove_owned_fixture(path, token, identity):
                raise RuntimeError("Test launch unverified; QA fixture retained")
        finally:
            s.shutdown()
            s.server_close()


def comparison(app, bin, n, r):
    guard()
    # Do not risk forwarding URLs to an existing personal browser instance.
    # Require an isolated authorized test desktop with no same-named browser.
    for proc in psutil.process_iter(["name"]):
        if (proc.info["name"] or "").lower() == bin.name.lower():
            record("samples.jsonl", {"app":app,"tabs":n,"run":r,
                    "result":"BLOCKED_EXISTING_BROWSER"})
            raise RuntimeError("Existing comparison browser; use isolated desktop")
    s, url = fixture.start()
    profile = tempfile.TemporaryDirectory(
        prefix="NexoraCompare-", ignore_cleanup_errors=True
    )
    args = [
        bin,
        "--user-data-dir=" + profile.name,
        "--no-first-run",
        "--no-default-browser-check",
        "--window-size=1120,715",
        "--new-window",
    ]
    args.extend(url + "/page" + str(i) for i in range(n))
    row = {"app": app, "tabs": n, "run": r, "before": baseline(), "scenario": "batch_restore", "profile": "fresh"}
    started = time.monotonic()
    launcher = subprocess.Popen(
        args, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL
    )
    root = None
    try:

        def find():
            for p in psutil.process_iter(["name"]):
                if (p.info["name"] or "").lower() != bin.name.lower():
                    continue
                try:
                    if p.create_time() < time.time() - (time.monotonic() - started) - 1:
                        continue
                    cmd = p.cmdline()
                    if os.path.normcase(os.path.abspath(p.exe())) != os.path.normcase(str(bin)):
                        continue
                    if (
                        args[1] in cmd
                        and not any(i.startswith("--type=") for i in cmd)
                        and visible(p.pid, "Chrome_WidgetWin_1")
                    ):
                        return p
                except psutil.Error:
                    pass

        root = checked_wait(find, 16)
        launcher.poll()
        row["visible_ms"] = round(1000 * (time.monotonic() - started), 1)
        checked_wait(lambda: ready_count(s) == n, 40)
        row["load_ms"] = round((time.monotonic() - started) * 1000, 1)
        row.update(measure(root.pid, profile=profile.name))
        row["pages_ready"] = ready_count(s)
        row["result"] = "OK_DOM_MARKER"
        record("samples.jsonl", row)
    except PressureStop:
        record("samples.jsonl", dict(row, result="ABORTED_RESOURCE_PRESSURE", pages_ready=ready_count(s)))
        raise
    except (TimeoutError, psutil.Error) as ex:
        record("samples.jsonl", dict(row, result="BLOCKED_" + type(ex).__name__, pages_ready=ready_count(s)))
        raise
    finally:
        if root and root.is_running():
            # Recheck profile ownership and identity before posting close.
            try:
                ownership = args[1] in root.cmdline() and root.is_running()
            except psutil.Error:
                ownership = False
            if not ownership:
                profile._finalizer.detach()
                s.shutdown()
                s.server_close()
                raise RuntimeError("Profile ownership no longer verified")
            for h in visible(root.pid, "Chrome_WidgetWin_1"):
                g.PostMessage(h, c.WM_CLOSE, 0, 0)
            try:
                root.wait(80)
            except psutil.TimeoutExpired:
                print(
                    "Profile still running after WM_CLOSE. Stop further trials.",
                    flush=True,
                )
                profile._finalizer.detach()
                raise
        s.shutdown()
        s.server_close()
        if root is None:
            # Unverified owner: leave temporary directory; never close another browser.
            profile._finalizer.detach()
        else:
            profile.cleanup()


def soak(minutes):
    s, url = server.start()
    a = Browser()
    start = time.monotonic()
    try:
        a.click(6)
        a.go(url + "/dynamic")
        checked_wait(lambda: a.text(100) == "Nexora dynamic", 20)
        g.ShowWindow(a.h, c.SW_MINIMIZE)
        start = time.monotonic()
        for i in range(minutes + 1):
            guarded_sleep(max(0, start + i * 60 - time.monotonic()))
            record(
                "soak.jsonl",
                {
                    "app": "Office Lite",
                    "tabs": 1,
                    "run": i,
                    "last": sample(a.p.pid),
                    "elapsed": time.monotonic() - start,
                },
            )
        record("soak.jsonl", {"app":"Office Lite", "tabs":1, "result":"COMPLETE_SAMPLING_ONLY", "elapsed":time.monotonic()-start})
    except PressureStop:
        record("soak.jsonl", {"app":"Office Lite","tabs":1,"result":"ABORTED_RESOURCE_PRESSURE","elapsed":time.monotonic()-start})
        raise
    finally:
        a.close()
        s.shutdown()
        s.server_close()


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description="Authorized isolated Windows benchmark")
    cli.add_argument("task", choices=["Balanced","Office Lite","opera","edge","chrome","yandex","soak"])
    cli.add_argument("repeats", type=int, help="Short repeats; minutes for soak")
    cli.add_argument("tabs", nargs="*",type=int)
    cli.add_argument("--low-end", action="store_true")
    cli.add_argument("--binary", type=pathlib.Path, help="Explicit installed browser executable for peer batch test")
    args = cli.parse_args()
    if args.repeats < 1:
        cli.error("At least one repeat/minute required")
    idle = psutil.virtual_memory()
    reserve = reserve_bytes(idle.total, idle.available, args.low_end)
    session = {"app":args.task,"result":"PLAN","ram_bytes":idle.total,
               "idle_available":idle.available,"reserve":reserve,"os":platform.version(),
               "logical_processors":psutil.cpu_count(),"low_end":args.low_end,
               "requested_counts":args.tabs,"repeats_or_minutes":args.repeats,
               "comparison_note":"Different sequential and batch scenarios are not directly comparable."}
    record("plan.jsonl",session)
    if args.task == "soak":
        validate_plan(idle.total,[1],args.low_end)
        guard()
        soak(args.repeats)
    else:
        validate_plan(idle.total,args.tabs,args.low_end)
        if args.task in ("opera","edge","chrome","yandex"):
            if 0 in args.tabs: cli.error("Peer batch tests require at least one URL")
            default = {
                "opera": pathlib.Path(os.environ["LOCALAPPDATA"])/"Programs/Opera GX/opera.exe",
                "edge": pathlib.Path(os.environ.get("ProgramFiles(x86)","C:/Program Files (x86)"))/"Microsoft/Edge/Application/msedge.exe",
                "chrome": pathlib.Path(os.environ.get("ProgramFiles","C:/Program Files"))/"Google/Chrome/Application/chrome.exe",
                "yandex": pathlib.Path(os.environ["LOCALAPPDATA"])/"Yandex/YandexBrowser/Application/browser.exe",
            }[args.task]
            binary = (args.binary or default).resolve()
            if not binary.is_file():
                record("samples.jsonl", {"app":args.task,"result":"BLOCKED_EXECUTABLE_MISSING"})
                raise SystemExit(2)
        for i in range(int(os.environ.get("FIRST_RUN", "0")),args.repeats):
            for n in args.tabs:
                if args.task in ("opera","edge","chrome","yandex"):
                    comparison(args.task,binary,n,i)
                else:
                    native_trials(args.task,n,i)
