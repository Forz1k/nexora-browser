"""Loopback-only fixtures. No request logs or external resources."""
import http.server, threading, time

class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass
    def do_GET(self):
        path = self.path.split("?", 1)[0]
        self.server.hits.append((path, time.monotonic()))
        if path == "/redirect":
            self.send_response(302)
            self.send_header("Location", "/done")
            self.end_headers()
            return
        if path == "/slow":
            time.sleep(3)
        title = "Nexora " + path.strip("/").replace("/", "-") if path.strip("/").isalnum() else "Fixture"
        body = {
            "/dynamic": "<p id=n>0</p><script>setInterval(()=>n.textContent++,100)</script>",
            "/heavy": "<script>const items=new Uint8Array(32*1024*1024);items.fill(3)</script>",
            "/popup": "<script>window.open('/unexpected')</script>",
            "/external": "<script>location.href='mailto:example@example.invalid'</script>",
            "/permission": "<script>navigator.geolocation.getCurrentPosition(()=>document.title='Granted',()=>document.title='Denied')</script>",
            "/bridge": "<script>try{window.chrome.webview.postMessage({action:'invalid-test'});document.title='Call returned'}catch(e){document.title='Rejected'}</script>",
            "/form": "<label>Имя <input autofocus></label>",
            "/file": "Synthetic download",
        }.get(path, "<p>Страница загружена. Только локальные данные.</p><a href='/form'>Проверка формы</a>")
        data = (f"<!doctype html><meta charset=utf-8><title>{title}</title><style>body{{margin:10% auto;max-width:660px;font:18px Segoe UI;background:#fafbff;color:#232942}}small,a{{color:#595ad6}}</style><small>NEXORA / LOCAL QA</small><h1>{title}</h1>"+body).encode()
        self.send_response(200)
        self.send_header("Content-Type","text/html; charset=utf-8")
        self.send_header("Cache-Control","no-store")
        self.send_header("Content-Length",str(len(data)))
        if path == "/file":
            self.send_header("Content-Disposition",'attachment; filename="fixture.txt"')
        self.end_headers()
        try:
            self.wfile.write(data)
        except OSError:
            pass

def start(port=0, context=None):
    server=http.server.ThreadingHTTPServer(("127.0.0.1",port),Handler)
    if context:
        server.socket=context.wrap_socket(server.socket,server_side=True)
    server.hits=[]
    threading.Thread(target=server.serve_forever,daemon=True).start()
    return server,"http"+("s" if context else "")+"://127.0.0.1:"+str(server.server_port)

if __name__=="__main__":
    s,url=start(8765)
    print(url,flush=True)
    try:
        threading.Event().wait()
    except KeyboardInterrupt:
        s.shutdown()
