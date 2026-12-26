"""Public landing pages only. Never log query strings, page contents or account data."""

import json
import pathlib
import time
from urllib.parse import urlsplit

from native import Browser, g, wait

cases = {
    "Google Search": "https://www.google.com/search?q=webview2",
    "Yandex": "https://ya.ru/",
    "YouTube": "https://www.youtube.com/",
    "GitHub": "https://github.com/",
    "ChatGPT": "https://chatgpt.com/",
    "VK": "https://vk.com/",
    "Telegram Web": "https://web.telegram.org/",
    "Docs": "https://docs.google.com/",
    "Drive": "https://drive.google.com/",
    "Microsoft 365": "https://www.microsoft365.com/",
    "PDF": "https://www.w3.org/WAI/ER/tests/xhtml/testfiles/resources/pdf/dummy.pdf",
}


def run():
    out = pathlib.Path("qa")
    out.mkdir(exist_ok=True)
    records = []
    a = Browser()
    try:
        for name, url in cases.items():
            row = {"site": name, "initial": urlsplit(url).hostname, "result": "BLOCKED"}
            start = time.monotonic()
            try:
                a.go(url)
                wait(
                    lambda: (
                        a.text(4) == "Стоп"
                        or (
                            a.text(100)
                            and not a.text(100).startswith("http")
                            and a.text(14)
                        )
                    ),
                    18,
                )
                wait(
                    lambda: (
                        a.text(4) == "Обновить"
                        or "не загружена" in g.GetWindowText(a.h)
                        or "TLS" in g.GetWindowText(a.h)
                    ),
                    22,
                )
                time.sleep(0.8)
                title = a.text(100).casefold()
                host = urlsplit(a.text(14)).hostname
                status = g.GetWindowText(a.h)
                row["effective_host"] = host
                if "TLS" in status:
                    row["reason"] = "TLS failure"
                elif "не загружена" in status:
                    row["reason"] = "navigation error"
                elif any(
                    x in title
                    for x in [
                        "moment",
                        "captcha",
                        "verify",
                        "робот",
                        "проверка",
                        "denied",
                        "не уда",
                        "access restricted",
                        "доступ ограничен",
                        "403",
                        "blocked",
                        "error",
                        "unavailable",
                    ]
                ):
                    row["reason"] = "challenge or error title"
                elif host and any(
                    x in host for x in ("accounts.google.", "login.", "auth.")
                ):
                    row["reason"] = "sign-in redirect"
                elif (
                    host
                    and title
                    and not title.startswith(("http:", "https:"))
                    and "1 / 1" in status
                ):
                    row["result"] = "PASS"
                    row["reason"] = "navigation and title only"
                else:
                    row["reason"] = "unconfirmed"
            except TimeoutError:
                row["reason"] = "timeout"
                if a.text(4) == "Стоп":
                    a.click(4)
            row["seconds"] = round(time.monotonic() - start, 2)
            records.append(row)
            print(row, flush=True)
            (out / "sites.json").write_text(json.dumps(records, indent=2))
            a.click(1)
            a.click(200)
    finally:
        a.close()


if __name__ == "__main__":
    run()
