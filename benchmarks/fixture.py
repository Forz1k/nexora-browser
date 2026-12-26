"""Dedicated loopback-only browser benchmark fixture, same content for all engines."""
import http.server
import re
import threading
import time

class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args): pass
    def do_GET(self):
        match = re.fullmatch(r"/(page|ready)([0-9]{1,3})", self.path)
        if not match:
            self.send_error(404)
            return
        kind, page = match.groups()
        self.server.hits.append((self.path, time.monotonic()))
        if kind == "ready":
            data = b""
            code, content = 204, "text/plain"
        else:
            code, content = 200, "text/html; charset=utf-8"
            data = f"""<!doctype html><meta charset=utf-8><title>Nexora page{page}</title>
<h1>Nexora page{page}</h1><label>Имя <input id=name></label><p>Локальные данные.</p>
<script>document.addEventListener('DOMContentLoaded',()=>{{
  if(document.querySelector('#name') instanceof HTMLInputElement)
    fetch('/ready{page}',{{cache:'no-store'}}).catch(()=>{{}});
}});</script>""".encode()
        self.send_response(code)
        self.send_header("Content-Type", content)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        if data:
            try: self.wfile.write(data)
            except OSError: pass

def start():
    server = http.server.ThreadingHTTPServer(("127.0.0.1",0), Handler)
    server.hits = []
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server, f"http://127.0.0.1:{server.server_port}"
