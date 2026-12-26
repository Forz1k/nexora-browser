"""Black-box Windows QA. Only use with generated profiles and local fixtures."""

import datetime
import ipaddress
import json
import pathlib
import secrets
import ssl
import tempfile
import time

import psutil
import server
from native import Browser, c, g, visible, wait
from menu_v04 import choose as menu

out = pathlib.Path("qa")
out.mkdir(exist_ok=True)
results = []


def test(name, check):
    try:
        wait(check, 5)
        status = "PASS"
    except (TimeoutError, OSError, ValueError, AssertionError) as e:
        status = "FAIL " + type(e).__name__
    print(name, status, flush=True)
    results.append({"case": name, "status": status})
    (out / "native.json").write_text(json.dumps(results, indent=2))


def local_tls():
    from cryptography import x509
    from cryptography.hazmat.primitives import hashes, serialization
    from cryptography.hazmat.primitives.asymmetric import rsa
    from cryptography.x509.oid import NameOID

    key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    name = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "localhost")])
    now = datetime.datetime.now(datetime.UTC)
    cert = (
        x509.CertificateBuilder()
        .subject_name(name)
        .issuer_name(name)
        .public_key(key.public_key())
        .serial_number(101)
        .not_valid_before(now - datetime.timedelta(minutes=1))
        .not_valid_after(now + datetime.timedelta(hours=1))
        .add_extension(
            x509.SubjectAlternativeName(
                [x509.IPAddress(ipaddress.ip_address("127.0.0.1"))]
            ),
            False,
        )
        .sign(key, hashes.SHA256())
    )
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    with tempfile.TemporaryDirectory() as d:
        path = pathlib.Path(d) / "self.pem"
        path.write_bytes(
            key.private_bytes(
                serialization.Encoding.PEM,
                serialization.PrivateFormat.PKCS8,
                serialization.NoEncryption(),
            )
            + cert.public_bytes(serialization.Encoding.PEM)
        )
        ctx.load_cert_chain(path)
    return server.start(context=ctx)


def run():
    def snapshot_matches(file, expected):
        try:
            data = json.loads(file.read_text(encoding="utf-8"))
            tabs = data["tabs"]
            urls = [t.get("url", "") for t in tabs]
            active = data["active"]
            return (data["version"] == 3 and tabs[active] == {"kind": "web", "url": expected}
                    and len(data["pinned"]) == len(urls)
                    and all(not u or ("?" not in u and "#" not in u) for u in urls))
        except (FileNotFoundError, UnicodeError, KeyError, ValueError, IndexError, TypeError):
            return False

    s, url = server.start()
    tls, secure = local_tls()
    a = Browser()
    status = lambda: g.GetWindowText(a.h)
    title = lambda: a.text(100)
    try:
        time.sleep(0.35)
        a.shot(str(out / "start.png"))
        test(
            "native-only", lambda: not psutil.Process(a.p.pid).children(recursive=True)
        )
        from pywinauto import Desktop

        def automation():
            top = Desktop(backend="uia").window(handle=a.h)
            return (
                len(top.descendants(control_type="Edit")) == 1
                and len(top.descendants(control_type="Button")) >= 8
            )

        test("UIA edit and buttons", automation)
        a.go("javascript:void(0)")
        test(
            "address rejection",
            lambda: (
                "Недопустимый" in status() and not psutil.Process(a.p.pid).children()
            ),
        )
        a.go(url + "/redirect")
        wait(lambda: title() == "Nexora done", 25)
        test("effective redirect", lambda: a.text(14) == url + "/done")
        a.go(url + "/form")
        test("form document", lambda: title() == "Nexora form")
        a.click(2)
        test("back", lambda: title() == "Nexora done")
        a.click(3)
        test("forward", lambda: title() == "Nexora form")
        wait(lambda: a.text(4) == "Обновить")
        a.click(4)
        test("reload", lambda: sum(x[0] == "/form" for x in s.hits) >= 2)
        wait(lambda: a.text(4) == "Обновить")
        a.click(6)
        a.click(1)
        a.go(url + "/dynamic")
        test("second tab", lambda: a.text(101) == "Nexora dynamic")
        a.click(100)
        test(
            "switch", lambda: a.text(14) == url + "/form" and a.text(6) == "Office Lite"
        )
        g.SetWindowPos(
            a.h, 0, 0, 0, 1024, 630, c.SWP_NOMOVE | c.SWP_NOZORDER | c.SWP_NOACTIVATE
        )
        time.sleep(0.9)
        a.shot(str(out / "office.png"))
        test(
            "resize", lambda: g.GetWindowRect(a.h)[2] - g.GetWindowRect(a.h)[0] == 1024
        )
        menu(a,"Закрепить / открепить")
        wait(lambda:a.text(10)=="Открепить" and a.text(100).startswith("• "))
        menu(a,"Приостановить вкладку…")
        test("pin prevents sleep", lambda: "Сон недоступен" in status())
        menu(a,"Закрепить / открепить")
        wait(lambda:a.text(10)=="Закрепить" and not a.text(100).startswith("• "))
        menu(a,"Приостановить вкладку…")
        dlg = wait(lambda: visible(a.p.pid, "#32770"))[0]
        g.PostMessage(g.GetDlgItem(dlg, 1), c.BM_CLICK, 0, 0)
        test("manual suspend", lambda: "Сон" in title())
        a.click(100)
        test("resume", lambda: title() == "Nexora form" and a.text(14) == url + "/form")
        a.click(201)
        test("close", lambda: "1 / 1" in status())
        a.go(url + "/bridge")
        wait(lambda: title() in ("Call returned", "Rejected"), 15)
        print("WebView2 postMessage observation", title(), flush=True)
        time.sleep(0.5)
        test(
            "unexpected IPC cannot create a tab or navigate",
            lambda: "1 / 1" in status() and a.text(14) == url + "/bridge",
        )
        for path, match in [("permission", "Denied")]:
            a.go(url + "/" + path)
            test(path, lambda match=match: match in title())
        for path, match in [
            ("popup", "заблокировано"),
            ("file", "Загрузки файлов отключены"),
            ("external", "запрещ"),
        ]:
            a.go(url + "/" + path)
            test(path, lambda match=match: match in status())
            print("notice", status(), flush=True)
            time.sleep(0.35)
        test("no popup request", lambda: not any(p == "/unexpected" for p, t in s.hits))
        a.go(secure + "/invalid")
        test(
            "self-signed certificate cancelled",
            lambda: "TLS" in status() and not tls.hits,
        )
        print("tls", status(), flush=True)
        a.go(url + "/slow")
        wait(lambda: a.text(4) == "Стоп")
        a.click(4)
        test("stop", lambda: a.text(4) == "Обновить" and title() != "Nexora slow")
        a.go("http://127.0.0.1:1/unreachable")
        test("unreachable", lambda: "не загружена" in status())
        a.go(url + "/heavy")
        test("32 MiB page", lambda: title() == "Nexora heavy")
        for _ in range(25):
            a.click(1)
            a.click(201)
        test(
            "25 open-close cycles",
            lambda: "1 / 1" in status() and title() == "Nexora heavy",
        )
        a.go(url + "/slow")
    finally:
        a.close()
    test("close pending navigation", lambda: a.p.returncode == 0)
    run_id = str(secrets.randbits(64))
    p = pathlib.Path(tempfile.gettempdir()) / ("NexoraQA-" + run_id)
    assert not p.exists()
    a = Browser("--qa=" + run_id)
    try:
        a.go(url + "/restart?test=1#fragment")
        wait(lambda: a.text(100) == "Nexora restart", 25)
        time.sleep(1.3)
        expected = url + "/restart"
        test(
            "snapshot excludes query",
            lambda: (
                snapshot_matches(p / "session.json", expected)
            ),
        )
        a.p.kill()
        a.p.wait(5)
        time.sleep(2)
        a = Browser("--qa=" + run_id)
        time.sleep(0.4)
        test(
            "lazy shell crash recovery",
            lambda: not psutil.Process(a.p.pid).children() and expected in a.text(100),
        )
        a.click(100)
        wait(lambda: a.text(100) == "Nexora restart", 25)
        test("restore on selection", lambda: a.text(14) == expected)
    finally:
        a.close()
        import shutil

        time.sleep(1)
        shutil.rmtree(p, ignore_errors=True)
    s.shutdown()
    tls.shutdown()
    if any(x["status"] != "PASS" for x in results):
        raise SystemExit(1)


if __name__ == "__main__":
    run()
