"""Private Windows QA: deterministic sharing violation and restart on a native-only tab.
Does not claim a power-cut test, a real disk-full test, or a mid-fsync crash."""
import json
import pathlib
import secrets
import shutil
import tempfile
import time

import win32con as c
import win32file
from native import Browser, wait


def run():
    output = pathlib.Path("qa/storage-windows.json")
    output.parent.mkdir(exist_ok=True)
    records = {}

    def record(case, ok):
        records[case] = "PASS" if ok else "FAIL"
        output.write_text(json.dumps(records, indent=2), encoding="utf-8")
        if not ok:
            raise AssertionError(case)

    ident = str(secrets.randbits(96))
    root = pathlib.Path(tempfile.gettempdir()) / ("NexoraQA-" + ident)
    root.mkdir(exist_ok=False)
    current = root / "session.json"
    backup = root / "session.bak"
    before = b'{"version":2,"urls":[""],"office":false,"active":0,"pinned":[false]}'
    current.write_bytes(before)
    shell = None
    h = None
    try:
        # Windows must permit normal reads but refuse the atomic replace while this handle lives.
        h = win32file.CreateFile(str(current), c.GENERIC_READ, c.FILE_SHARE_READ | c.FILE_SHARE_WRITE,
                                 None, c.OPEN_EXISTING, c.FILE_ATTRIBUTE_NORMAL, None)
        shell = Browser("--qa=" + ident)
        shell.click(6)
        wait(lambda: backup.exists(), 12)  # real pre-replace LKG work by this generation
        time.sleep(0.35)
        record("LKG captured before refused replace",
               not json.loads(backup.read_text(encoding="utf-8"))["office"])
        record("locked committed session remains byte-identical", current.read_bytes() == before)
        # Exact originally spawned process handle. Never select by process name.
        shell.p.kill()
        shell.p.wait(8)
        shell = None
        h.Close()
        h = None
        shell = Browser("--qa=" + ident)
        record("relaunch restores last committed preference", "Balanced" in shell.text(6))
        shell.click(6)
        wait(lambda: json.loads(current.read_text(encoding="utf-8")).get("office") is True, 12)
        record("save works once other handle is gone", True)
        shell.close()
        record("graceful exit", shell.p.returncode == 0)
    finally:
        if h is not None:
            h.Close()
        if shell is not None and shell.p.poll() is None:
            shell.close()
        shutil.rmtree(root)


if __name__ == "__main__":
    run()
