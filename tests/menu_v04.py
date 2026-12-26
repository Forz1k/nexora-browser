"""Choose an actual visible popup menu item in this synthetic browser, not a hidden V0.3 button."""
import ctypes as C
from ctypes import wintypes as W
from pywinauto import mouse
from native import c,g,wp,wait,send_bounded

def choose(app,caption):
    if app.p.poll() is not None:raise ValueError("closed test app")
    if g.GetForegroundWindow()!=app.h:g.SetForegroundWindow(app.h)
    # Scope the menu position to the native menu button, not the previous fixture.
    h=app.control(20);l,t,r,b=g.GetWindowRect(h)
    if not g.IsWindowVisible(h) or r<=l or b<=t:raise ValueError('menu button not visible')
    x,y=(l+r)//2,(t+b)//2
    if g.GetAncestor(g.WindowFromPoint((x,y)),2)!=app.h:raise ValueError("button is obstructed")
    mouse.click(coords=(x,y))
    def popup():
        rows=[]
        def window(a,_):
            if g.IsWindowVisible(a) and g.GetClassName(a)=='#32768' and wp.GetWindowThreadProcessId(a)[1]==app.p.pid:
                rows.append(a)
        g.EnumWindows(window,None)
        return rows[0] if len(rows)==1 else None
    menu=wait(popup,5);mh=send_bounded(menu,0x01E1)  # MN_GETHMENU on this live native popup only
    u=C.windll.user32
    u.GetMenuItemCount.argtypes=[W.HMENU];u.GetMenuStringW.argtypes=[W.HMENU,W.UINT,W.LPWSTR,C.c_int,W.UINT]
    u.GetMenuItemRect.argtypes=[W.HWND,W.HMENU,W.UINT,C.POINTER(W.RECT)]
    matches=[]
    for i in range(u.GetMenuItemCount(mh)):
        s=C.create_unicode_buffer(256)
        if u.GetMenuStringW(mh,i,s,len(s),0x400)>0 and s.value==caption:
            q=W.RECT()
            if u.GetMenuItemRect(None,mh,i,C.byref(q)) and q.right>q.left and q.bottom>q.top:
                matches.append(((q.left+q.right)//2,(q.top+q.bottom)//2))
    if len(matches)!=1 or popup()!=menu:raise ValueError('requested item not found in owned menu')
    pt=matches[0]
    if g.WindowFromPoint(pt)!=menu:raise ValueError('popup item is obscured')
    mouse.click(coords=pt);wait(lambda:not g.IsWindow(menu) or not g.IsWindowVisible(menu),5)
