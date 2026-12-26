"""Synthetic playback only. Respect the system volume and autoplay policies."""

import json
import pathlib
import time

import server
from native import Browser, c, g, wait


def run():
    s, url = server.start()
    results = {}
    a = Browser()
    try:
        g.SendMessage(a.edit, c.WM_SETTEXT, 0, "кириллица 123")
        results["Cyrillic address input"] = (
            "PASS" if a.text(14) == "кириллица 123" else "FAIL"
        )
        a.go(url + "/video")
        wait(lambda: a.text(100) == "Video playing", 30)
        results["muted canvas video"] = "PASS"
        a.click(1)
        a.go(url + "/audio")
        wait(lambda: a.text(101).startswith("Audio "), 15)
        a.click(100)
        time.sleep(3)
        results["low level synthetic background audio context"] = a.text(101)
        results["video tab returned"] = a.text(100)
        a.click(101)
        a.click(10)
        time.sleep(0.3)
        a.shot("qa/media.png")
    finally:
        pathlib.Path("qa/media.json").write_text(json.dumps(results, indent=2))
        print(results)
        a.close()
        s.shutdown()


if __name__ == "__main__":
    run()
