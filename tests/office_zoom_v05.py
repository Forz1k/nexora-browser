"""Actual WebView zoom verified by the CSS viewport of a controlled document, not a settings label."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import re
from threading import Thread
from native import Browser, wait, g
from pywinauto.keyboard import send_keys

class Doc(BaseHTTPRequestHandler):
    def log_message(self, *_): pass
    def do_GET(self):
        if self.path!='/doc':
            self.send_error(404);return
        body=b"""<!doctype html><meta charset=utf-8><title>Office</title><article>
        <h1>Office sample</h1><input value=sample><p>Document</p></article><script>
        function report(){document.title='Zoom '+innerWidth}
        addEventListener('resize',report);addEventListener('load',report);report()</script>"""
        self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Cache-Control','no-store')
        self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)

def main():
    with ThreadingHTTPServer(('127.0.0.1',0),Doc) as srv:
        worker=Thread(target=srv.serve_forever,daemon=True);worker.start()
        app=None
        try:
            app=Browser();app.go(f'http://127.0.0.1:{srv.server_port}/doc')
            def width():
                m=re.fullmatch(r'Zoom (\d+)',app.text(100));return int(m[1]) if m else 0
            before=wait(width,25)
            if g.GetForegroundWindow()!=app.h:g.SetForegroundWindow(app.h)
            # Alt-free sender, no global clipboard or data. Exercise the same keys that a user types.
            def keys(s):
                if g.GetForegroundWindow()!=app.h:raise RuntimeError('Synthetic QA window lost focus')
                send_keys(s,pause=.08,vk_packet=False)
            keys('^{VK_ADD}'); small=wait(lambda: (n:=width()) and n<before*.9 and n,10)
            keys('^{VK_SUBTRACT}'); wait(lambda:abs(width()-before)<=2,10)
            keys('^{VK_ADD}'); wait(lambda:0<width()<before*.9,10)
            keys('^0'); wait(lambda:abs(width()-before)<=2,10)
            print('OFFICE_ZOOM PASS Ctrl+Plus / Minus / 0; real CSS widths:',before,small)
        finally:
            if app: app.close()
            srv.shutdown();worker.join(5)
if __name__=='__main__':main()
