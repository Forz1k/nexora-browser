"""Restart the same synthetic profile and activate a single lazy record."""

import json
import pathlib
import secrets
import shutil
import subprocess
import tempfile
import time

import psutil
from run import Browser, baseline, group, measure, record, server, wait


def gpu(pid):
    ids = ",".join(str(p.pid) for p in group(pid))
    try:
        raw = subprocess.check_output(
            [
                "powershell.exe",
                "-NoProfile",
                "-Command",
                "./scripts/Measure-TestGPU.ps1 -ProcessIds " + ids,
            ],
            timeout=25,
        )
        return json.loads(raw.decode("ascii"))
    except (subprocess.SubprocessError, ValueError):
        return None


def run():
    s, url = server.start()
    run_id = str(secrets.randbits(64))
    path = pathlib.Path(tempfile.gettempdir()) / ("NexoraQA-" + run_id)
    path.mkdir()
    try:
        for i in range(6):
            (path / "session.json").write_text(
                json.dumps(
                    {
                        "office": True,
                        "urls": [url + "/page" + str(n) for n in range(30)],
                    }
                )
            )
            before = baseline()
            s.hits.clear()
            a = Browser("--qa=" + run_id)
            try:
                time.sleep(0.5)
                assert not s.hits and not psutil.Process(a.p.pid).children()
                row = {
                    "app": "Office Lite",
                    "tabs": 30,
                    "run": i,
                    "before": before,
                    "visible_ms": a.ms,
                    "profile": "new" if i == 0 else "warm",
                }
                t = time.perf_counter()
                a.click(101)
                wait(
                    lambda a=a: (
                        a.text(101) == "Nexora page0" and a.text(4) == "Обновить"
                    ),
                    35,
                )
                row["restore_ms"] = round((time.perf_counter() - t) * 1000, 1)
                row.update(measure(a.p.pid))
                assert {path for path, t in s.hits if path != "/favicon.ico"} == {
                    "/page0"
                }
                row["live_pages"] = 1
                if i in (0, 5):
                    row["gpu"] = gpu(a.p.pid)
                record("restore.jsonl", row)
            finally:
                a.close()
                time.sleep(2)
    finally:
        s.shutdown()
        shutil.rmtree(path, ignore_errors=True)


if __name__ == "__main__":
    run()
