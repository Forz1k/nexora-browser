"""Private Windows QA: deterministic sharing violation and restart on a native-only tab.
Does not claim a power-cut test, a real disk-full test, or a mid-fsync crash."""
import os
import json
import pathlib
import secrets
import shutil
import tempfile
import time

import win32con as c
import win32file
from native import Browser, wait, visible, g


def run():
    output = pathlib.Path("qa/storage-windows.json")
    output.parent.mkdir(exist_ok=True)
    records = {}

    def record(case, ok):
        records[case] = "PASS" if ok else "FAIL"
        print(case, records[case], flush=True)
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
        shell = None

        # Actual GUI confirmation and actual sharing violation, separate fixture state.
        # Post WM_COMMAND to the exact owned window (same handler as the menu).
        before = json.dumps({"version": 2, "urls": [""], "office": False,
                             "active": 0, "pinned": [False],
                             "history": ["https://synthetic.invalid/forget"],
                             "bookmarks": ["https://synthetic.invalid/keep"]}).encode()
        # Guest startup intentionally drops history/bookmarks. A named profile is needed;
        # point only this new child at a unique disposable LOCALAPPDATA, never the owner's.
        local=root / "Private Windows test"
        current=local / "NexoraBrowser" / "Work" / "session.json"
        current.parent.mkdir(parents=True,exist_ok=False)
        current.write_bytes(before)
        h = win32file.CreateFile(str(current), c.GENERIC_READ,
                                 c.FILE_SHARE_READ | c.FILE_SHARE_WRITE,
                                 None, c.OPEN_EXISTING, c.FILE_ATTRIBUTE_NORMAL, None)
        from unittest.mock import patch
        with patch.dict(os.environ, {"LOCALAPPDATA": str(local)}):
            shell = Browser("--profile=Work")
        def confirm_history_clear():
            g.PostMessage(shell.h, c.WM_COMMAND, 25, 0)
            dlg = wait(lambda: visible(shell.p.pid, "#32770"), 8)[0]
            g.PostMessage(g.GetDlgItem(dlg, 1), c.BM_CLICK, 0, 0)
            wait(lambda: not visible(shell.p.pid, "#32770"), 8)
        confirm_history_clear()
        wait(lambda: ("не подтверждена" in g.GetWindowText(shell.h).lower()
                      or "не удалось сохранить" in g.GetWindowText(shell.h).lower()), 12)
        record("clear failure reports no durable confirmation",
               "очистка подтверждена" not in g.GetWindowText(shell.h).lower())
        record("clear failure retains original primary", current.read_bytes() == before)
        h.Close()
        h = None
        confirm_history_clear()
        wait(lambda: "очистка подтверждена" in g.GetWindowText(shell.h).lower(), 12)
        data = json.loads(current.read_text(encoding="utf-8"))
        record("clear success acknowledges only matching committed snapshot",
               data.get("history") == [] and data.get("bookmarks") == ["https://synthetic.invalid/keep"])
        shell.close()
        record("clear scenario graceful exit", shell.p.returncode == 0)

        # Both sessions share only the synthetic profile above, not the machine user's profile.
        import psutil
        with patch.dict(os.environ, {"LOCALAPPDATA": str(local)}):
            shell = Browser("--profile=Work")
        g.PostMessage(shell.h,c.WM_COMMAND,43,0)
        wait(lambda:g.IsWindowVisible(shell.control(343)) and "При запуске: последняя вкладка" in shell.text(343))
        shell.click(343)
        wait(lambda:"При запуске: список вкладок" in shell.text(343))
        shell.close()
        record("visible startup setting persists",json.loads(current.read_text(encoding="utf-8"))["appearance"]["startup_list"] is True)
        with patch.dict(os.environ, {"LOCALAPPDATA": str(local)}):
            shell = Browser("--profile=Work")
        wait(lambda:g.IsWindowVisible(shell.control(64)) and g.IsWindowVisible(shell.control(61)))
        record("selected startup list is native without runtime children",not psutil.Process(shell.p.pid).children(recursive=True))
        shell.close()
        record("startup setting verifies clean close",shell.p.returncode==0)
    finally:
        if h is not None:
            h.Close()
        if shell is not None and shell.p.poll() is None:
            shell.close()
        shutil.rmtree(root)


if __name__ == "__main__":
    run()
