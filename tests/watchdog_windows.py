"""Private hosted WebView2 fault test; ONLY cfg(test) executable can hold callbacks.
Reads no desktop/clipboard, uses only exact subprocess windows and a benign loopback page.
This test is not a substitute for the release-binary GUI suite or client Windows QA.
"""
import contextlib
import hashlib
import http.server
import json
import os
import pathlib
import subprocess
import threading
import time

def main():
    if os.name!="nt" or os.getenv("RUNNER_ENVIRONMENT")!="github-hosted" or os.getenv("GITHUB_ACTIONS")!="true":
        raise SystemExit("NOT_RUN: disposable hosted Windows only")
    from native import Browser,c,g,visible,wait,send_bounded
    out=pathlib.Path("qa");out.mkdir(exist_ok=True)
    records={"scope":"instrumented rust test executable; real WebView2; not release-binary or Windows client qualification"}
    def record(name,expected):
        records[name]="PASS" if expected else "FAIL"
        (out/"watchdog-v04.json").write_text(json.dumps(records,indent=2),encoding="utf-8")
        print("V04_WATCHDOG "+json.dumps({"case":name,"status":records[name]}),flush=True)
        if not expected:raise AssertionError(name)
    built=subprocess.run(["cargo","test","--locked","-p","nexora","--bin","nexora","--no-run","--message-format=json"],
        check=True,capture_output=True,text=True)
    exes=[v["executable"] for line in built.stdout.splitlines() if (v:=json.loads(line)).get("reason")=="compiler-artifact" and v.get("executable") and v["target"]["name"]=="nexora" and v["profile"]["test"]]
    if len(exes)!=1:raise RuntimeError("exact test executable missing")
    def identity():
        with open(exes[0],"rb") as stream:return hashlib.file_digest(stream,"sha256").hexdigest()
    before_hash=identity()
    print("V04_WATCHDOG_TEST_EXE_BEFORE="+before_hash,flush=True)
    class Fixture(http.server.BaseHTTPRequestHandler):
        count=0
        def log_message(self,*args):pass
        def do_GET(self):
            if self.path!="/draft":
                self.send_error(404);return
            Fixture.count+=1
            body=b"""<!doctype html><meta charset=utf-8><title>starting</title><textarea id=x></textarea><script>
            x.value='synthetic stored in live DOM only';let n=0;
            setInterval(()=>document.title='Draft '+(++n)+' '+(x.value?'present':'lost'),250)</script>"""
            self.send_response(200);self.send_header("Content-Length",str(len(body)));self.send_header("Content-Type","text/html");self.send_header("Cache-Control","no-store");self.end_headers();self.wfile.write(body)
    server=http.server.ThreadingHTTPServer(("127.0.0.1",0),Fixture)
    threading.Thread(target=server.serve_forever,daemon=True).start()
    url="http://127.0.0.1:%d/draft"%server.server_port
    def cmd(a,i):g.PostMessage(a.h,c.WM_COMMAND,i,0)
    @contextlib.contextmanager
    def harness(mode,case):
        a=Browser.__new__(Browser)
        path=out/("watchdog-"+case+".log")
        with path.open("wb") as stream:
            a.p=subprocess.Popen([exes[0],"--exact","tests::hosted_callbacks","--ignored","--nocapture"],
                env=dict(os.environ,NEXORA_TEST_CALLBACK=mode),stdout=stream,stderr=subprocess.STDOUT)
            try:
                a.h=wait(lambda:visible(a.p.pid),15)[0];a.edit=a.control(14)
                yield a
                a.close()
                record(case+" clean shutdown",a.p.returncode==0)
            finally:
                if a.p.poll() is None:
                    if getattr(a,"h",None):a.close()
                    else:a.p.kill();a.p.wait(8)
        return
    def wait_log(case,what,timeout):
        wait(lambda:what in (out/("watchdog-"+case+".log")).read_bytes(),timeout)
    def title(a):return g.GetWindowText(a.h)
    def live(a):return a.text(100).startswith("Draft ") and a.text(100).endswith("present")
    try:
        # A live ordinary DOM. No user-data reset/reload may be used for timeout recovery.
        for cancel in [False, True]:
            case="sleep-esc-close" if cancel else "sleep-deadline"
            with harness("sleep",case) as a:
                a.go(url);wait(lambda:live(a),35);before=Fixture.count
                cmd(a,8)
                dlg=wait(lambda:visible(a.p.pid,"#32770"),8)[0]
                g.PostMessage(g.GetDlgItem(dlg,1),c.BM_CLICK,0,0)
                wait_log(case,b"QA_HELD_REAL_COMPLETION",12)
                cmd(a,100)
                wait(lambda:"ожидание сна" in title(a).lower(),5)
                if cancel:cmd(a,16)
                wait(lambda:"без перезагрузки" in title(a).lower(),12)
                last=a.text(100)
                wait(lambda:live(a) and a.text(100)!=last,5)
                record(case+" same document advanced after verified wake",Fixture.count==before)
                if cancel:
                    cmd(a,15)  # close exact ordinary tab while original completion is held
                    wait(lambda:not a.text(100).startswith("Draft "),4)
                wait_log(case,b"QA_RELEASED_ORIGINAL_COMPLETION",18)
                if not cancel:
                    last=a.text(100);wait(lambda:live(a) and a.text(100)!=last,5)
                record(case+" old completion non-destructive",Fixture.count==before and a.p.poll() is None)
        for mode,fragment in [("env","запуске среды"),("view","создании вкладки")]:
            case=mode+"-deadline"
            with harness(mode,case) as a:
                before=Fixture.count
                a.go(url);wait_log(case,b"QA_HELD_REAL_COMPLETION",35)
                wait(lambda:fragment in title(a).lower(),30)
                record(case+" timeout does not navigate",Fixture.count==before)
                cmd(a,18);wait(lambda:live(a),35)
                wait_log(case,b"QA_RELEASED_ORIGINAL_COMPLETION",42)
                last=a.text(100);wait(lambda:live(a) and a.text(100)!=last,8)
                record(case+" stale completion after retry left newer document intact",Fixture.count==before+1)
    finally:
        server.shutdown();server.server_close()
        after_hash=identity()
        statuses=[v for k,v in records.items() if k!="scope"]
        print("V04_WATCHDOG_TEST_EXE_AFTER="+after_hash,flush=True)
        print("V04_WATCHDOG_SUMMARY "+json.dumps({"expected":12,"executed":len(statuses),"passed":statuses.count("PASS"),"identity_stable":before_hash==after_hash}),flush=True)
    if len(statuses)!=12 or statuses.count("PASS")!=12 or before_hash!=after_hash:
        raise AssertionError("incomplete or changed fault-instrumented executable")
if __name__=="__main__":main()
