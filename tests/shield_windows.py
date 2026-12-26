"""Actual QA browser, NEW synthetic guest only. No external URL, COM debugging, screenshots or profile reads."""
import json
import re
from collections import Counter
from pathlib import Path
from menu_v04 import choose
from native import Browser, g, wait
from shield_fixture import fixture


def panel(app):
    # Owner-visible entry works at both normal and compact widths. No hidden control commands.
    site = app.control(412)
    if site and g.IsWindowVisible(site):
        app.click(412)
    else:
        choose(app, "О сайте")
    def read():
        t = app.text(62)
        mode = re.search(r"Shield: (Off|Basic)\b", t)
        n = re.search(r"Blocked: (\d+)\b", t)
        if mode and n:
            return mode[1], int(n[1])
    return wait(read, 8)


def leave(app):
    app.click(63)
    wait(lambda: not g.IsWindowVisible(app.control(62)), 8)


def ensure_mode(app, wanted):
    mode, _ = panel(app)
    try:
        if mode != wanted:
            app.click(340)
            wait(lambda: "Shield: " + wanted in app.text(62), 8)
    finally:
        leave(app)


def settled(app, top):
    app.go(top + "/office")
    wait(lambda: app.text(100) == "Office home", 30)


def trial(app, f, top, case, shielded, expected_mode="Basic", *, reload_page=False, slot=100):
    print("SHIELD_V05_CASE", case, "reload" if reload_page else "navigate", "tab", slot-100, flush=True)
    done_before = f.completions(case)
    before = Counter(f.snapshot())
    mode, blocked0 = panel(app)
    assert mode == expected_mode
    leave(app)
    if reload_page:
        wait(lambda: app.text(4) == "Обновить", 12)
        app.click(4)  # the visible native reload control; same URL and same tab
    else:
        app.go(top + "/case/" + case)
    expected_mark = "Shield " + case + (" 1/0/0" if shielded else " 1/1/1")
    wait(lambda: app.text(slot) == expected_mark and f.completions(case) == done_before + 1, 30)
    # Native tab title is set ONLY after both script loads, fetch status/payload and
    # the on-page <output> were updated. The fixture has no CSS that hides ad assets.
    delta = Counter(f.snapshot()) - before
    expected = Counter(documents=1, useful=1)
    if not shielded:
        expected.update(ad=1, tracker=1)
    if case == "redirect":
        expected.update(redirect=1)
    assert delta == expected, (case, dict(delta), dict(expected))
    mode, blocked1 = panel(app)
    leave(app)
    assert mode == expected_mode
    assert blocked1 - blocked0 == (2 if shielded else 0), (case, blocked0, blocked1)
    row = dict(case=case, mode=mode, marker=expected_mark, requests=dict(delta),
               reload=reload_page, slot=slot-100, native_block_delta=blocked1-blocked0)
    print("SHIELD_V05_VERIFIED", json.dumps(row), flush=True)
    return row


def run():
    rows = []
    app = None
    with fixture() as f:
        try:
            app = Browser()
            top, other = f.pages
            settled(app, top)
            initial, blocked = panel(app)
            assert (initial, blocked) == ("Off", 0), "new guest must start Off with no retained counters"
            leave(app)
            rows.append(trial(app, f, top, "off", False, "Off"))
            settled(app, top)
            ensure_mode(app, "Basic")
            rows.append(trial(app, f, top, "basic", True))
            rows.append(trial(app, f, top, "basic", True, reload_page=True))
            settled(app, top)
            panel(app)
            app.click(341)  # real visible exact-current-origin exception toggle
            leave(app)
            rows.append(trial(app, f, top, "except", False))
            app.click(1)  # fresh tab/controller, keep the first document alive
            app.go(other + "/office")
            wait(lambda: app.text(101) == "Office home", 30)
            rows.append(trial(app, f, other, "other", True, slot=101))  # SAME host, different port
            app.click(201)  # close only the synthetic second tab via its visible control
            wait(lambda: app.text(100) == "Shield except 1/1/1", 15)
            settled(app, top)
            panel(app)
            app.click(341)
            leave(app)
            rows.append(trial(app, f, top, "revoke", True))
            settled(app, top)
            rows.append(trial(app, f, top, "redirect", True))
            app.close()
            assert app.p.returncode == 0
            app = Browser()
            settled(app, top)
            ensure_mode(app, "Basic")
            rows.append(trial(app, f, top, "restart", True))
        finally:
            if app is not None:
                app.close()
    assert app.p.returncode == 0
    return rows


if __name__ == "__main__":
    try:
        rows = run()
    except Exception as error:
        print("SHIELD_V05_FAILED", type(error).__name__, flush=True)
        raise
    # Synthetic case labels/counts only; no URLs, query strings, paths on the machine, cookies, or captures.
    text = json.dumps(rows, ensure_ascii=False, indent=2)
    Path("qa").mkdir(exist_ok=True)
    Path("qa/shield-network-v05.json").write_text(text, encoding="utf-8")
    print("SHIELD_V05_SYNTHETIC", text)
