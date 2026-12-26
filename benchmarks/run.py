"""Run from the repository root on Windows in an interactive test desktop."""

import ctypes
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import time

import psutil

sys.path.insert(0, "tests")
import server
from native import Browser, c, g, visible, wait

out = pathlib.Path("qa")
out.mkdir(exist_ok=True)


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
    }


def group(pid):
    root = psutil.Process(pid)
    return [root] + root.children(recursive=True)


def sample(pid):
    items = group(pid)
    row = dict(
        count=len(items),
        missing=0,
        private_ws=0,
        private_bytes=0,
        read=0,
        write=0,
        faults=0,
        cpu=0,
        **baseline(),
    )
    for p in items:
        try:
            mem = p.memory_full_info()
            io = p.io_counters()
            cpu = p.cpu_times()
            row["private_ws"] += mem.uss
            row["private_bytes"] += mem.private
            row["read"] += io.read_bytes
            row["write"] += io.write_bytes
            row["faults"] += mem.num_page_faults
            row["cpu"] += cpu.user + cpu.system
        except psutil.Error:
            row["missing"] += 1
    return row


def measure(pid, duration=2):
    settle = float(os.environ.get("NEXORA_SETTLE_SECONDS", "1.5"))
    time.sleep(settle)
    begin = time.monotonic()
    a = sample(pid)
    time.sleep(duration)
    b = sample(pid)
    seconds = time.monotonic() - begin
    return {
        "settle": settle,
        "first": a,
        "last": b,
        "seconds": seconds,
        "cpu_percent": round(
            100 * (b["cpu"] - a["cpu"]) / seconds / psutil.cpu_count(), 4
        ),
    }


def record(file, row):
    print(
        row["app"],
        row.get("tabs"),
        row.get("run"),
        row.get("result", "OK"),
        round(row.get("last", {}).get("private_ws", 0) / 1048576, 1),
        row.get("last", {}).get("missing"),
        flush=True,
    )
    with (out / file).open("a", encoding="utf-8") as f:
        f.write(json.dumps(row) + "\n")


def native_trials(mode, n, r):
    s, url = server.start()
    base = baseline()
    a = Browser()
    try:
        if mode == "Office Lite":
            a.click(6)
            assert a.text(6) == "Office Lite"
        start = time.monotonic()
        row = {"app": mode, "tabs": n, "run": r, "before": base, "visible_ms": a.ms}
        for i in range(n):
            if psutil.virtual_memory().available < 3 * 1024**3:
                raise RuntimeError("Low memory stop")
            if i:
                a.click(1)
            a.go(url + "/page" + str(i))
            wait(lambda i=i: any(p == "/page" + str(i) for p, t in s.hits), 20)
            wait(
                lambda i=i: (
                    a.text(4) == "Обновить"
                    and a.text(100 + i % 6) == "Nexora page" + str(i)
                ),
                20,
            )
        row["load_ms"] = round((time.monotonic() - start) * 1000, 2)
        row.update(measure(a.p.pid))
        row["pages_seen"] = len({p for p, t in s.hits if p.startswith("/page")})
        record("samples.jsonl", row)
    finally:
        a.close()
        s.shutdown()


def comparison(app, bin, n, r):
    s, url = server.start()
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
    row = {"app": app, "tabs": n, "run": r, "before": baseline()}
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
                    if (
                        args[1] in cmd
                        and not any(i.startswith("--type=") for i in cmd)
                        and visible(p.pid, "Chrome_WidgetWin_1")
                    ):
                        return p
                except psutil.Error:
                    pass

        root = wait(find, 16)
        launcher.poll()
        row["visible_ms"] = round(1000 * (time.monotonic() - started), 1)
        wait(lambda: len({p for p, t in s.hits if p.startswith("/page")}) == n, 20)
        row["load_ms"] = round((time.monotonic() - started) * 1000, 1)
        row.update(measure(root.pid))
        row["pages_seen"] = len({p for p, t in s.hits if p.startswith("/page")})
        record("samples.jsonl", row)
    except (TimeoutError, psutil.Error) as ex:
        record("samples.jsonl", dict(**row, result="BLOCKED " + type(ex).__name__))
        raise
    finally:
        if root and root.is_running():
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
        profile.cleanup()


def soak(minutes):
    s, url = server.start()
    a = Browser()
    try:
        a.click(6)
        a.go(url + "/dynamic")
        wait(lambda: a.text(100) == "Nexora dynamic", 20)
        g.ShowWindow(a.h, c.SW_MINIMIZE)
        start = time.monotonic()
        for i in range(minutes + 1):
            time.sleep(max(0, start + i * 60 - time.monotonic()))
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
            if psutil.virtual_memory().available < 3 * 1024**3:
                break
    finally:
        a.close()
        s.shutdown()


if __name__ == "__main__":
    task = sys.argv[1]
    if task == "soak":
        soak(int(sys.argv[2]))
    else:
        for i in range(int(os.environ.get("FIRST_RUN", "0")), int(sys.argv[2])):
            for n in map(int, sys.argv[3:]):
                if task == "opera":
                    comparison(
                        "Opera GX",
                        pathlib.Path(os.environ["LOCALAPPDATA"])
                        / "Programs/Opera GX/opera.exe",
                        n,
                        i,
                    )
                elif task == "edge":
                    comparison(
                        "Edge",
                        pathlib.Path(os.environ["ProgramFiles(x86)"])
                        / "Microsoft/Edge/Application/msedge.exe",
                        n,
                        i,
                    )
                else:
                    native_trials(task, n, i)
