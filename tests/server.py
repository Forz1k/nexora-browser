"""Loopback-only fixtures. No request logs or external resources."""

import http.server
import threading
import time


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
        title = (
            "Nexora " + path.strip("/").replace("/", "-")
            if path.strip("/").isalnum()
            else "Fixture"
        )
        body = {
            "/video": """<video autoplay muted playsinline></video><script>
                const canvas=document.createElement('canvas'), ctx=canvas.getContext('2d');
                const player=document.querySelector('video');
                setInterval(()=>{ctx.fillStyle='#414b93';ctx.fillRect(0,0,300,150);
                ctx.fillStyle='white';ctx.fillRect((performance.now()/10)%280,60,20,20)},100);
                player.srcObject=canvas.captureStream(10);
                player.onplaying=()=>{document.title='Video playing'};
                </script>""",
            "/audio": """<script>
                const context=new AudioContext(), out=context.createGain();
                out.gain.value=0.0001; out.connect(context.destination);
                const clip=context.createBuffer(1,context.sampleRate,context.sampleRate);
                const samples=clip.getChannelData(0);
                for(let i=0;i<samples.length;i++)samples[i]=Math.random()-.5;
                const source=context.createBufferSource();source.buffer=clip;
                source.loop=true;source.connect(out);source.start();
                setInterval(()=>document.title='Audio '+context.state,250);
                </script>""",
            "/dynamic": "<p id=n>0</p><script>setInterval(()=>n.textContent++,100)</script>",
            "/heavy": "<script>const items=new Uint8Array(32*1024*1024);items.fill(3)</script>",
            "/popup": "<script>window.open('/unexpected')</script>",
            "/external": "<script>location.href='mailto:example@example.invalid'</script>",
            "/permission": "<script>navigator.geolocation.getCurrentPosition(()=>document.title='Granted',()=>document.title='Denied')</script>",
            "/bridge": "<script>try{window.chrome.webview.postMessage({action:'newTab',url:'/unexpected'});document.title='Call returned'}catch(e){document.title='Rejected'}</script>",
            "/form": "<label>Имя <input autofocus></label>",
            "/file": "Synthetic download",
        }.get(
            path,
            "<p>Страница загружена. Только локальные данные.</p><a href='/form'>Проверка формы</a>",
        )
        data = (
            f"<!doctype html><meta charset=utf-8><title>{title}</title><style>body{{margin:10% auto;max-width:660px;font:18px Segoe UI;background:#fafbff;color:#232942}}small,a{{color:#595ad6}}</style><small>NEXORA / LOCAL QA</small><h1>{title}</h1>"
            + body
        ).encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Length", str(len(data)))
        if path == "/file":
            self.send_header(
                "Content-Disposition", 'attachment; filename="fixture.txt"'
            )
        self.end_headers()
        try:
            self.wfile.write(data)
        except OSError:
            pass


def start(port=0, context=None):
    server = http.server.ThreadingHTTPServer(("127.0.0.1", port), Handler)
    if context:
        server.socket = context.wrap_socket(server.socket, server_side=True)
    server.hits = []
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server, "http" + ("s" if context else "") + "://127.0.0.1:" + str(
        server.server_port
    )


if __name__ == "__main__":
    s, url = start(8765)
    print(url, flush=True)
    try:
        threading.Event().wait()
    except KeyboardInterrupt:
        s.shutdown()
