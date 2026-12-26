"""Loopback-only real-window F3 evidence; no clipboard/file-picker or real accounts.
Does not read or send coordinates, clipboard data, real URLs, paths or machine details.
App-window-only capture of a synthetic PDF. A blank capture is not a render PASS.
"""
import http.server
import json
import pathlib
import tempfile
import threading
import time
from urllib.parse import urlsplit


def make_pdf():
    # Real uncompressed, valid one-page PDF with two deliberate geometric markers.
    stream = b"0 0.8 0.8 rg 35 405 420 140 re f\n1 0.5 0 rg 35 180 420 140 re f\n"
    objs = [b"<< /Type /Catalog /Pages 2 0 R >>", b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 500 650] /Resources << >> /Contents 4 0 R >>",
            b"<< /Length " + str(len(stream)).encode() + b" >>\nstream\n" + stream + b"endstream"]
    data = bytearray(b"%PDF-1.4\n%\xfb\xfa\xf9\xf8\n")
    offsets = []
    for i, block in enumerate(objs, 1):
        offsets.append(len(data))
        data.extend(str(i).encode() + b" 0 obj\n" + block + b"\nendobj\n")
    xref = len(data)
    data.extend(b"xref\n0 5\n0000000000 65535 f \n")
    for pos in offsets:
        data.extend(f"{pos:010} 00000 n \n".encode())
    data.extend(f"trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode())
    return bytes(data)


CHILD = """<!doctype html><meta charset=utf-8><title>starting</title><script>
function result(s){document.title=s;parent.postMessage(s,'*')}
if(!navigator.geolocation){result('Unavailable')}else{
  navigator.geolocation.getCurrentPosition(()=>result('Granted'),
   e=>result(e.code===1?'Denied':'Unavailable'),{timeout:2500});
}</script>"""


class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        path = urlsplit(self.path).path
        if path == "/sample.pdf":
            body, content = make_pdf(), "application/pdf"
        elif path == "/request":
            body, content = CHILD.encode(), "text/html;charset=utf-8"
        elif path in ("/same", "/cross", "/opaque"):
            url = self.server.other if path == "/cross" else self.server.origin
            flag = "sandbox='allow-scripts'" if path == "/opaque" else ""
            page = f"""<!doctype html><title>waiting for frame</title><script>
            addEventListener('message',e=>{{const f=document.querySelector('iframe');
            if(f && e.source===f.contentWindow && ['Granted','Denied','Unavailable'].includes(e.data))
            document.title='{path[1:]}:'+e.data;}});</script>
            <iframe {flag} allow='geolocation' src='{url}/request'></iframe>"""
            body, content = page.encode(), "text/html;charset=utf-8"
        else:
            self.send_error(404)
            return
        self.send_response(200)
        self.send_header("Content-Type", content)
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        try:
            self.wfile.write(body)
        except OSError:
            pass


def run():
    from PIL import Image
    from native import Browser, wait
    servers = [http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler) for _ in range(2)]
    for i, s in enumerate(servers):
        s.origin = f"http://127.0.0.1:{s.server_port}"
        s.other = f"http://127.0.0.1:{servers[1-i].server_port}"
        threading.Thread(target=s.serve_forever, daemon=True).start()
    output = pathlib.Path("qa")
    output.mkdir(exist_ok=True)
    records = {}
    app = None
    try:
        app = Browser()
        for path, state in [("/request", "Denied"), ("/same", "same:Denied"),
                            ("/cross", "cross:Denied"), ("/opaque", "opaque:Denied")]:
            try:
                app.go(servers[0].origin + path)
                wait(lambda: app.text(14) == servers[0].origin + path and app.text(100) == state, 15)
                records[path] = "PASS: observable denial; reason not inferred"
            except (TimeoutError, RuntimeError):
                records[path] = "UNVERIFIED: expected final denial not observed"
        app.go(servers[0].origin + "/sample.pdf")
        evidence = output / "synthetic-pdf.png"
        # Allow asynchronous renderer startup. A server GET or content type is not a rendering oracle.
        def has_markers():
            with tempfile.TemporaryDirectory() as d:
                sample = pathlib.Path(d) / "probe.png"
                app.shot(str(sample))
                with Image.open(sample) as img:
                    rgb = img.convert("RGB")
                # Color and vertical ordering distinguish actual fixture from native chrome.
                pix = rgb.load()
                turquoise, orange = [], []
                for y in range(110, rgb.height, 5):
                    for x in range(15, rgb.width-15, 5):
                        r,g,b = pix[x,y]
                        if r<35 and g>160 and b>160 and abs(g-b)<28:
                            turquoise.append(y)
                        elif r>210 and 75<g<170 and b<40:
                            orange.append(y)
                if (len(turquoise)>50 and len(orange)>50 and
                    (sum(turquoise)/len(turquoise)) + 30 < sum(orange)/len(orange)):
                    rgb.save(evidence)
                    return True
            time.sleep(.25)
            return False
        try:
            wait(has_markers, 18)
            records["pdf"] = "PASS: both rendered geometric markers"
        except (OSError, RuntimeError, TimeoutError, AssertionError):
            records["pdf"] = "UNVERIFIED: render or capture path; PDF UI controls NOT RUN"
    finally:
        try:
            if app:
                app.close()
        finally:
            for s in servers:
                s.shutdown()
                s.server_close()
            (output / "window-effects.json").write_text(json.dumps(records,indent=2),encoding="utf-8")
    print(json.dumps(records))
    if len(records) != 5 or any(not v.startswith("PASS:") for v in records.values()):
        raise SystemExit(1)


if __name__ == "__main__":
    run()
