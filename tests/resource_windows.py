"""Headed, loopback-only V0.3 state preservation and discard assertions."""
import http.server, threading, tempfile, pathlib, secrets, sys
sys.path.insert(0,str(pathlib.Path(__file__).resolve().parents[1]/"benchmarks"))
from run import remove_owned_fixture
from native import Browser,c,g,visible,wait,send_bounded

class Page(http.server.BaseHTTPRequestHandler):
    def log_message(self,*args): pass
    def do_GET(self):
        if self.path.split("?",1)[0]!="/draft":
            self.send_response(204);self.end_headers();return
        self.server.requests+=1
        doc=b"""<!doctype html><meta charset=utf-8><title>starting</title><textarea id=d></textarea><script>
document.title='Draft ready';d.value='SYNTHETIC-DRAFT';
document.addEventListener('visibilitychange',()=>{if(!document.hidden){document.title=d.value==='SYNTHETIC-DRAFT'?'Draft retained':'Draft lost';}});
</script>"""
        self.send_response(200);self.send_header('Content-Type','text/html');self.send_header('Cache-Control','no-store');self.send_header('Content-Length',str(len(doc)));self.end_headers();self.wfile.write(doc)
from menu_v04 import choose as menu

def run():
    server=http.server.ThreadingHTTPServer(('127.0.0.1',0),Page);server.requests=0
    threading.Thread(target=server.serve_forever,daemon=True).start()
    token=str(secrets.randbits(96));profile=pathlib.Path(tempfile.gettempdir())/('NexoraQA-'+token)
    profile.mkdir(exist_ok=False);st=profile.lstat();identity=(st.st_dev,st.st_ino)
    app=None
    def passed(name):print('RESOURCE_CASE',name,'PASS',flush=True)
    try:
        app=Browser('--qa='+token);base='http://127.0.0.1:'+str(server.server_port)+'/draft'
        app.go(base+'?synthetic=one#frag');wait(lambda:app.text(100)=='Draft ready',30)
        initial=server.requests
        assert app.text(14)==base+'?synthetic=one#frag';passed('live query and fragment kept')
        g.PostMessage(app.h,c.WM_COMMAND,33,0);wait(lambda:app.text(6)=='Custom')
        for idx in range(1,5):
            send_bounded(app.h,c.WM_COMMAND,32)
            try:wait(lambda:app.text(100+idx)=='NEXORA READER READY',30)
            except TimeoutError:
                cap=g.GetWindowText(app.h);label=app.text(100+idx)
                print("RESOURCE_DIAGNOSTIC",idx,{"blocked":'Схема или адрес запрещены' in cap,"failed":'Не удалось' in cap or 'недоступны' in cap or 'не загружена' in cap,"empty":label=='Новая вкладка',"loading":app.text(4)!='Обновить',"selected":cap.endswith(f'{idx+1} / {idx+1}')},flush=True);raise
            if idx==1:
                menu(app,"Закрепить / открепить")
                wait(lambda:app.text(10)=="Открепить" and app.text(101).startswith("• "),8) # observe actual protection before any reclaim
        wait(lambda:app.text(102).startswith('↥') or app.text(103).startswith('↥'),25)
        passed('host-owned hidden reader really discarded')
        assert not app.text(101).startswith('↥');passed('pinned reader not discarded')
        idx=102 if app.text(102).startswith('↥') else 103
        app.click(idx);wait(lambda:app.text(idx)=='NEXORA READER READY' and app.text(4)=='Обновить',30);passed('discarded reader rematerialized')
        app.click(100);wait(lambda:app.text(100)=='Draft retained')
        assert server.requests==initial;passed('unknown web editor and original document retained')
        def ask(button):
            g.PostMessage(app.h,c.WM_COMMAND,31,0)
            d=wait(lambda:visible(app.p.pid,'#32770'))[0]
            g.PostMessage(g.GetDlgItem(d,button),c.BM_CLICK,0,0)
            wait(lambda:not g.IsWindow(d))
        ask(2);assert app.text(100)=='Draft retained' and server.requests==initial;passed('manual discard cancel preserves live state')
        ask(1);wait(lambda:app.text(100).startswith('↥'));passed('manual discard requires confirmation')
        app.click(100);wait(lambda:app.text(14)==base and app.text(100)=='Draft ready',30)
        assert server.requests>initial;passed('explicit discard restores sanitized GET only')
        app.close();assert app.p.returncode==0;passed('clean exit')
    finally:
        if app and app.p.poll() is None:app.close()
        server.shutdown();server.server_close()
        if app and app.p.returncode==0:
            assert remove_owned_fixture(profile,token,identity),'isolated fixture cleanup failed'
if __name__=='__main__':run()
