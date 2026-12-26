"""Private, ephemeral loopback documents and content. No browser, DNS changes, request logs or external fetches."""
from collections import Counter
from contextlib import contextmanager, ExitStack
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import threading
import urllib.parse

CASES = {"off", "basic", "except", "revoke", "other", "again", "restart", "redirect"}
ASSETS = {"/ad.js": "ad", "/useful.js": "useful", "/tracker": "tracker"}


class Fixture:
    def __init__(self):
        self._counts = Counter()
        self._lock = threading.Lock()
        self._done = Counter()
        self.pages = []
        self.assets = ""

    def mark(self, name):
        with self._lock:
            self._counts[name] += 1

    def snapshot(self):
        with self._lock:
            return dict(self._counts)

    def completions(self, case):
        with self._lock:
            return self._done[case]

    def finish(self, case):
        with self._lock:
            self._done[case] += 1

    def html(self, case):
        # Format solely literal, whitelisted case labels and our ephemeral port.
        doc = """<!doctype html><meta charset=utf-8><title>Office fixture</title>
        <style>body{background:#fafbff;color:#232942;margin:10vh auto;max-width:620px;font:18px system-ui}
        label{display:block;margin:1.2em 0}output{font-family:monospace}</style>
        <h1>Office fixture</h1><label>Draft <input value="Sample paragraph"></label>
        <output id="result">Loading public sample assets…</output>
        <script>
        const origin='__ORIGIN__';
        async function script(path){return new Promise(resolve=>{let s=document.createElement('script');
            s.src=origin+path;s.onload=s.onerror=resolve;document.head.append(s);});}
        async function run(){
          await script('/useful.js');
          await script('__AD_PATH__');
          let tracker=0;try{const r=await fetch(origin+'/tracker',{cache:'no-store'});
            tracker=Number(r.ok && await r.text()==='test-counter');}catch(e){}
          const state='Shield __CASE__ '+Number(!!window.useful)+'/'+Number(!!window.ad)+'/'+tracker;
          document.getElementById('result').textContent=state;
          document.title=state;
          requestAnimationFrame(()=>fetch('/complete/__CASE__',{cache:'no-store'}).catch(()=>{}));
        }
        window.addEventListener('load',()=>requestAnimationFrame(()=>setTimeout(run,120)));
        </script>"""
        return (doc.replace("__CASE__", case).replace("__ORIGIN__", self.assets)
                .replace("__AD_PATH__", "/ad-redirect" if case == "redirect" else "/ad.js"))


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def send(self, code, body, mime="text/plain", location=None):
        data = body.encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", mime + "; charset=utf-8")
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("Referrer-Policy", "no-referrer")
        if self.headers.get("Origin") in self.server.fixture.pages:
            self.send_header("Access-Control-Allow-Origin", self.headers["Origin"])
            self.send_header("Vary", "Origin")
        if location:
            self.send_header("Location", location)
        self.end_headers()
        try:
            self.wfile.write(data)
        except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError):
            pass

    def do_GET(self):
        f = self.server.fixture
        path = urllib.parse.urlsplit(self.path).path
        if self.server.role == "assets":
            if path == "/ad-redirect":
                f.mark("redirect")
                return self.send(302, "", location="/ad.js")
            if path in ASSETS:
                key = ASSETS[path]
                f.mark(key)
                if key == "tracker":
                    return self.send(200, "test-counter")
                return self.send(200, "window." + key + "=true;", "text/javascript")
        elif path.startswith("/complete/") and path[10:] in CASES:
            f.finish(path[10:])  # QA sync fence only; excluded from ad/useful/document counters
            return self.send(200, "ok")
        elif path == "/office":
            return self.send(200, "<title>Office home</title><h1>Office home</h1>", "text/html")
        elif path.startswith("/case/") and path[6:] in CASES:
            f.mark("documents")
            return self.send(200, f.html(path[6:]), "text/html")
        self.send(404, "")


@contextmanager
def fixture():
    with ExitStack() as stack:
        f = Fixture()
        for role in ("assets", "top", "other_top"):
            server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
            server.fixture, server.role = f, role
            stack.callback(server.server_close)
            host = "localhost" if role == "assets" else "127.0.0.1"
            origin = f"http://{host}:{server.server_port}"
            if role == "assets":
                f.assets = origin
            else:
                f.pages.append(origin)
            thread = threading.Thread(target=server.serve_forever, kwargs={"poll_interval": .025}, daemon=True)
            thread.start()
            stack.callback(thread.join, 2)
            stack.callback(server.shutdown)
        yield f


if __name__ == "__main__":
    # Fixture self-check only; a real browser must independently render/execute the document.
    import urllib.request
    with fixture() as f:
        local = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        with local.open(f.pages[0]+"/case/off", timeout=3) as r:
            assert b"Office fixture" in r.read()
        for part in ASSETS:
            with local.open(f.assets+part, timeout=3) as r:
                assert r.status == 200 and r.read()
        assert f.snapshot() == {"documents":1, "ad":1, "useful":1, "tracker":1}
    print("loopback fixture self-check OK (not a browser qualification)")
