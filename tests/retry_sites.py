"""Follow-up navigation with a separately reported 60 second timeout."""

import json
import pathlib
import time
from urllib.parse import urlsplit

from native import Browser, g, wait
from sites import cases


def run():
    report = []
    for site in ("YouTube", "VK", "Drive", "PDF"):
        a = Browser()
        url = cases[site]
        try:
            a.go(url)
            start = time.monotonic()
            result = "BLOCKED"
            reason = "timeout"
            try:
                wait(
                    lambda a=a: (
                        a.text(4) == "Стоп" or "недоступ" in g.GetWindowText(a.h)
                    ),
                    22,
                )
                wait(lambda a=a: a.text(4) == "Обновить", 60)
                time.sleep(1)
                title = a.text(100).casefold()
                host = urlsplit(a.text(14)).hostname
                if "1 / 1" not in g.GetWindowText(a.h):
                    reason = "navigation error or policy"
                elif site == "Drive" and host == "accounts.google.com":
                    reason = "sign-in required"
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
                    reason = "challenge or error title"
                elif title and not title.startswith(("http:", "https:")):
                    result = "PASS"
                    reason = "landing navigation only"
                else:
                    reason = "no confirmed title"
                if site == "PDF" and host == "www.w3.org":
                    a.shot("qa/pdf.png")
            except TimeoutError:
                pass
            report.append(
                {
                    "site": site,
                    "result": result,
                    "reason": reason,
                    "seconds": round(time.monotonic() - start, 1),
                }
            )
            print(report[-1], flush=True)
            pathlib.Path("qa/site-retries.json").write_text(
                json.dumps(report, indent=2)
            )
        finally:
            a.close()


if __name__ == "__main__":
    run()
