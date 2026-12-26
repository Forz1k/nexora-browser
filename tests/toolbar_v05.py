"""Actual owned HWND geometry, text advances and input in a synthetic disposable Windows VM."""
import os
import ctypes as C
from ctypes import wintypes as W
from itertools import combinations
import json
import time

# Do not call native.py or launch a browser outside this explicit test environment.
def main():
    if os.name != 'nt' or os.environ.get('GITHUB_ACTIONS') != 'true' or os.environ.get('RUNNER_ENVIRONMENT') != 'github-hosted':
        raise SystemExit('NOT_RUN: disposable hosted Windows graphical session required')
    import win32clipboard as clip
    from pywinauto.keyboard import send_keys
    from pywinauto import mouse
    from native import Browser, c, g, wp, wait, send_bounded
    from menu_v04 import choose
    u,gd=C.windll.user32,C.windll.gdi32
    u.ChildWindowFromPointEx.argtypes=[W.HWND,W.POINT,W.UINT]; u.ChildWindowFromPointEx.restype=W.HWND
    u.GetDpiForWindow.argtypes=[W.HWND]; u.GetDpiForWindow.restype=W.UINT
    u.GetDC.argtypes=[W.HWND]; u.GetDC.restype=W.HDC
    u.ReleaseDC.argtypes=[W.HWND,W.HDC]
    gd.CreateFontW.argtypes=[C.c_int]*5+[W.DWORD]*8+[W.LPCWSTR]
    gd.CreateFontW.restype=W.HANDLE
    gd.SelectObject.argtypes=[W.HDC,W.HANDLE];gd.SelectObject.restype=W.HANDLE
    gd.DeleteObject.argtypes=[W.HANDLE]
    gd.GetTextExtentPoint32W.argtypes=[W.HDC,W.LPCWSTR,C.c_int,C.POINTER(W.SIZE)]
    u.GetClipboardOwner.restype=W.HWND
    ids=[2,3,4,14,5,412,6,7,20]
    def event(o): print('TOOLBAR_V05 '+json.dumps(o,ensure_ascii=True,allow_nan=False),flush=True)
    app=Browser()
    seq_seen=None
    def owned(h):
        return h and wp.GetWindowThreadProcessId(h)[1]==app.p.pid and g.GetAncestor(h,2)==app.h
    def visible_owned(i):
        h=app.control(i)
        return bool(owned(h) and g.IsWindowVisible(h))
    def bar_state():
        return (g.GetClientRect(app.h), u.GetDpiForWindow(app.h),
                tuple((i,g.GetWindowRect(app.control(i))) for i in ids if visible_owned(i)))
    def wait_layout(mode):
        # WM_SIZE / WM_COMMAND return to this process before the shell's posted
        # Event::Layout/Command are drained. Require the actual new horizontal /
        # vertical geometry and the menu's right margin within the *new* client.
        def ready():
            dpi=u.GetDpiForWindow(app.h)
            w=g.GetClientRect(app.h)[2]
            left,top,*_=g.GetWindowRect(app.control(2))
            x,y=g.ScreenToClient(app.h,(left,top))
            x*=96/dpi;y*=96/dpi
            menu_right=g.ScreenToClient(app.h,g.GetWindowRect(app.control(20))[2:])[0]
            current=(mode==40 and x<20 and y>24) or (mode==41 and x>65 and y<12) or (mode==42 and 55<=x<=65 and y<12)
            if not (current and 2<=(w-menu_right)*96/dpi<=10):
                return False
            first=bar_state()
            time.sleep(.05)
            return first if first==bar_state() else False
        return wait(ready,5)
    def realclick(i):
        def target():
            h=app.control(i)
            if not visible_owned(i) or not g.IsWindowEnabled(h) or g.GetForegroundWindow()!=app.h:
                return None
            l,t,r,b=g.GetWindowRect(h);pt=((l+r)//2,(t+b)//2)
            return pt if g.WindowFromPoint(pt)==h else None
        first=wait(target,5)
        # Mouse movement itself may give an asynchronous resize/focus event
        # time to change the hit target. No hidden control WM_COMMAND/BM_CLICK:
        # check the real coordinates again before any physical click.
        mouse.move(coords=first)
        pt=target()
        if first!=pt:
            raise ValueError(f'not a stable owned reachable button: {i}')
        event(dict(real_click=i,rect=list(g.GetWindowRect(app.control(i)))))
        mouse.click(coords=pt)
    class GuiInfo(C.Structure):
        _fields_=[('size',W.DWORD),('flags',W.DWORD)]+[(s,W.HWND) for s in
                  ('active','focus','capture','menu','move','caret')]+[('rect',W.RECT)]
    u.GetGUIThreadInfo.argtypes=[W.DWORD,C.POINTER(GuiInfo)];u.GetGUIThreadInfo.restype=W.BOOL
    def focus():
        info=GuiInfo();info.size=C.sizeof(info)
        ok=u.GetGUIThreadInfo(wp.GetWindowThreadProcessId(app.h)[0],C.byref(info))
        return info.focus if ok else None
    def keys(sequence):
        if g.GetForegroundWindow()!=app.h: raise ValueError('foreground left owned window')
        send_keys(sequence,pause=.025)
    def observe():
        dpi=u.GetDpiForWindow(app.h)
        if not dpi:raise ValueError('DPI unavailable')
        client=g.GetClientRect(app.h)
        # Reconstruct the actual owner-draw font on this process: GDI handles
        # are process-private. Both font selection and measurement use this HDC.
        dc=u.GetDC(app.h); font=gd.CreateFontW(-((13*dpi+48)//96),0,0,0,500,0,0,0,1,0,0,5,0,'Segoe UI')
        if not dc or not font: raise ValueError('GDI metrics unavailable')
        prev=gd.SelectObject(dc,font)
        rows={}
        try:
            for i in ids:
                h=app.control(i)
                if not g.IsWindowVisible(h):
                    if i not in (6,7,412): raise AssertionError(f'mandatory control hidden: {i}')
                    continue
                if not owned(h):raise AssertionError('foreign hit target')
                l,t,r,b=g.GetWindowRect(h);x,y=g.ScreenToClient(app.h,(l,t));right,bottom=g.ScreenToClient(app.h,(r,b))
                if not (0<=x<right<=client[2] and 0<=y<bottom<=client[3]):raise AssertionError(f'out of bounds: {i}')
                hit=u.ChildWindowFromPointEx(app.h,W.POINT((x+right)//2,(y+bottom)//2),1|2|4)
                if hit!=h:raise AssertionError(f'wrong center target: {i}')
                row=dict(rect=[x,y,right,bottom])
                if i in (412,6,7,20):
                    title=app.text(i)
                    if not title:raise AssertionError('missing accessible name')
                    compact=(right-x)*96<=34*dpi
                    if not compact:
                        sz=W.SIZE()
                        if not gd.GetTextExtentPoint32W(dc,title,len(title),C.byref(sz)) or sz.cx+6*dpi//96>right-x:
                            raise AssertionError(f'clipped label: {i}')
                        row['text_px']=sz.cx
                    row.update(label=title,icon_only=compact)
                rows[i]=row
        finally:
            gd.SelectObject(dc,prev);gd.DeleteObject(font);u.ReleaseDC(app.h,dc)
        for a,b in combinations(rows.values(),2):
            l,t,r,bt=a['rect'];l2,t2,r2,b2=b['rect']
            if min(r,r2)>max(l,l2) and min(bt,b2)>max(t,t2):raise AssertionError('overlapping native controls')
        return dict(client=client[2:],dpi=dpi,controls=rows)
    try:
        g.SetForegroundWindow(app.h)
        for width,height in ((1024,600),(1280,720),(1366,768),(1920,1080),(2560,1440),(3840,2160),(800,500)):
            g.MoveWindow(app.h,0,0,width,height,True)
            for cmd in (40,41,42):
                send_bounded(app.h,c.WM_COMMAND,cmd)
                wait_layout(cmd)
                obs=observe()
                ol,ot,orr,ob=g.GetWindowRect(app.h); actual=[orr-ol,ob-ot]
                event(dict(requested_outer=[width,height],actual_outer=actual,exact_outer=actual==[width,height],mode=cmd,**obs))
        # Independently exercise the actual compact icon button where measurable
        # (rather than only asserting it is present), then restore the initial mode.
        send_bounded(app.h,c.WM_COMMAND,41)
        wait_layout(41)
        if observe()['controls'].get(6,{}).get('icon_only'):
            realclick(6)
            wait(lambda:app.text(6)=='Office Lite')
            realclick(6)
            wait(lambda:app.text(6)=='Balanced')
            event(dict(compact_mode_click='PASS'))
        else:
            event(dict(compact_mode_click='NOT_RUN: observed client did not require a compact mode icon'))
        send_bounded(app.h,c.WM_COMMAND,40)
        wait_layout(40)
        g.MoveWindow(app.h,0,0,980,640,True)
        g.SetForegroundWindow(app.h)
        wait_layout(40)
        realclick(7)
        wait(lambda:visible_owned(370))
        if g.IsWindowVisible(app.control(62)): raise AssertionError('diagnostics initially expanded')
        realclick(370)
        wait(lambda:g.IsWindowVisible(app.control(62)) and 'V03 live=0;' in app.text(62),15)
        if 'МиБ' not in app.text(91) and 'UNAVAILABLE' not in app.text(91):
            raise AssertionError('resource summary does not match available measurement')
        realclick(370)
        wait(lambda:not g.IsWindowVisible(app.control(62)))
        keys('{ESC}');wait(lambda:not g.IsWindowVisible(app.control(63)))
        choose(app,'Настройки')
        wait(lambda:g.IsWindowVisible(app.control(343)) and 'При запуске: последняя вкладка' in app.text(343))
        realclick(343);wait(lambda:'При запуске: список вкладок' in app.text(343))
        keys('{ESC}');wait(lambda:not g.IsWindowVisible(app.control(63)))
        # Synthetic address only; never navigate. Verify long Unicode survives native selection/copy.
        addr='https://пример.invalid/'+'каталог/'*100+'?метка=тест#часть'
        keys('^l');wait(lambda:focus()==app.edit)
        send_bounded(app.edit,c.WM_SETTEXT,0,addr)
        # Place the caret at the end first so a merely stale selection cannot pass.
        send_bounded(app.edit,0x00b1,len(addr),len(addr));keys('^l')
        def selected_whole_address():
            sel=send_bounded(app.edit,0x00b0)
            return focus()==app.edit and app.text(14)==addr and (sel & 0xffff)==0 and (sel>>16)==len(addr)
        wait(selected_whole_address,5)
        before=u.GetClipboardSequenceNumber();keys('^c')
        def ours():
            owner=u.GetClipboardOwner()
            return owner and owned(owner) and u.GetClipboardSequenceNumber()!=before
        wait(ours,5)
        clip.OpenClipboard(app.h)
        try:
            if not ours() or clip.GetClipboardData(c.CF_UNICODETEXT)!=addr:raise AssertionError('copy differs')
            seq_seen=u.GetClipboardSequenceNumber()
        finally:clip.CloseClipboard()
        event(dict(status='PASS',clipboard='synthetic round trip',cases=21,mixed_dpi='NOT_RUN',narrator='NOT_RUN',ime='NOT_RUN'))
    except Exception as e:
        # Record only synthetic window geometry + owned control IDs, not
        # clipboard payload or captions from unrelated windows.
        event(dict(status='FAIL',error=type(e).__name__,client=bar_state()[0],
                   focus=g.GetDlgCtrlID(focus()) if owned(focus()) else None,
                   visible_panels=[i for i in (63,370,62,343) if visible_owned(i)],
                   geometry=bar_state()[2]))
        raise
    finally:
        if seq_seen is not None and u.GetClipboardSequenceNumber()==seq_seen and owned(u.GetClipboardOwner()):
            clip.OpenClipboard(app.h)
            try:
                if u.GetClipboardSequenceNumber()==seq_seen and owned(u.GetClipboardOwner()):clip.EmptyClipboard()
            finally:clip.CloseClipboard()
        app.close()

if __name__=='__main__':main()
