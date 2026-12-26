"""Actual owned HWND geometry, text advances and input in a synthetic disposable Windows VM."""
import os
import ctypes as C
from ctypes import wintypes as W
from itertools import combinations
import json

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
    def realclick(i):
        h=app.control(i); l,t,r,b=g.GetWindowRect(h);pt=((l+r)//2,(t+b)//2)
        if not (owned(h) and g.GetForegroundWindow()==app.h and g.IsWindowVisible(h) and g.WindowFromPoint(pt)==h):
            raise ValueError(f'not an owned reachable button: {i}')
        mouse.click(coords=pt)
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
                # Await WM_SIZE/queued command evidence, not the geometry of the previous mode.
                def layout_applied():
                    back=g.ScreenToClient(app.h,g.GetWindowRect(app.control(2))[:2])[0]*96/u.GetDpiForWindow(app.h)
                    return (cmd==40 and back<20) or (cmd==41 and back>65) or (cmd==42 and 55<=back<=65)
                wait(layout_applied,5)
                obs=observe()
                ol,ot,orr,ob=g.GetWindowRect(app.h); actual=[orr-ol,ob-ot]
                event(dict(requested_outer=[width,height],actual_outer=actual,exact_outer=actual==[width,height],mode=cmd,**obs))
        send_bounded(app.h,c.WM_COMMAND,40);g.MoveWindow(app.h,0,0,980,640,True)
        g.SetForegroundWindow(app.h)
        wait(lambda:g.IsWindowVisible(app.control(7)))
        realclick(7)
        wait(lambda:g.IsWindowVisible(app.control(370)))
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
        keys('^l');send_bounded(app.edit,c.WM_SETTEXT,0,addr);keys('^l')
        sel=send_bounded(app.edit,0x00b0)
        if (sel & 0xffff)!=0 or (sel>>16)!=len(addr):raise AssertionError('address not fully selected')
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
    finally:
        if seq_seen is not None and u.GetClipboardSequenceNumber()==seq_seen and owned(u.GetClipboardOwner()):
            clip.OpenClipboard(app.h)
            try:
                if u.GetClipboardSequenceNumber()==seq_seen and owned(u.GetClipboardOwner()):clip.EmptyClipboard()
            finally:clip.CloseClipboard()
        app.close()

if __name__=='__main__':main()
