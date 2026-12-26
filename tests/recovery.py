"""Fault-inject only in this test's own disposable WebView2 process group."""

import json
import os
import pathlib
import time

import psutil
import server
from native import Browser, c, g, send_bounded, wait


def run():
    output = pathlib.Path("qa/recovery.json")
    output.parent.mkdir(exist_ok=True)
    results = {}

    def result(name, ok):
        results[name] = "PASS" if ok else "FAIL"
        print(name, results[name], flush=True)
        output.write_text(json.dumps(results, indent=2))

    s, url = server.start()
    a = Browser()
    try:
        send_bounded(a.edit, c.WM_SETTEXT, 0, url + "/first")
        g.PostMessage(a.edit, c.WM_KEYDOWN, 13, 0)
        wait(lambda: a.text(100) == "Nexora first", 30)
        result("enter key", True)
        time.sleep(1)
        # Match only renderer descendants of this single, fresh QA shell.
        root = psutil.Process(a.p.pid)
        renderers = [
            p
            for p in root.children(recursive=True)
            if p.name().lower() == "msedgewebview2.exe"
            and "--type=renderer" in p.cmdline()
        ]
        assert renderers
        for child in renderers:
            if child.is_running() and child in root.children(recursive=True):
                child.terminate()
        wait(lambda: "Сбой WebView2" in g.GetWindowText(a.h))
        result("renderer failure reported", True)
        g.PostMessage(a.h, c.WM_KEYDOWN, 116, 0)
        wait(lambda: sum(1 for path, _ in s.hits if path == "/first") >= 2, 25)
        result("F5 recreated renderer", True)
        a.click(1)
        a.go(url + "/slow")
        a.click(201)
        time.sleep(4)
        result(
            "close during controller creation",
            a.p.poll() is None and a.text(100) == "Nexora first",
        )
        g.PostMessage(a.control(7), c.BM_CLICK, 0, 0)
        from native import visible

        dlg = wait(lambda: visible(a.p.pid, "#32770"))[0]
        result("diagnostic dialog", bool(dlg))
        g.PostMessage(dlg, c.WM_CLOSE, 0, 0)
        wait(lambda: not g.IsWindow(dlg))
    finally:
        a.close()
    # Invalid fixed runtime path is scoped to one new child process.
    key = "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER"
    if key not in os.environ:
        os.environ[key] = str((output.parent / "missing-runtime").resolve())
        try:
            a = Browser()
        finally:
            del os.environ[key]
        try:
            a.go(url + "/absent")
            time.sleep(3)
            result(
                "missing runtime",
                "недоступен" in g.GetWindowText(a.h)
                and not any(p == "/absent" for p, t in s.hits),
            )
        finally:
            a.close()
    else:
        results["missing runtime"] = "BLOCKED: existing process override"
        output.write_text(json.dumps(results, indent=2))
    s.shutdown()
    # A recorded failure or missing case must propagate through CI.
    if len(results) != 6 or any(v != "PASS" for v in results.values()):
        raise SystemExit(1)


if __name__ == "__main__":
    run()
