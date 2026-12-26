use super::*;
use windows_sys::Win32::{
    Graphics::Gdi::*,
    UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED},
};
thread_local! {static LIGHT:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
pub fn set_light(v: bool) {
    LIGHT.set(v);
}
fn bg() -> u32 {
    if LIGHT.get() {
        0xfaf8f6
    } else {
        0x17100e
    }
}
fn surface() -> u32 {
    if LIGHT.get() {
        0xfffdfb
    } else {
        0x241a17
    }
}
fn panel() -> u32 {
    if LIGHT.get() {
        0xf1e8e4
    } else {
        0x322420
    }
}
fn ink_color() -> u32 {
    if LIGHT.get() {
        0x2d201e
    } else {
        0xebe7e5
    }
}
fn dim() -> u32 {
    if LIGHT.get() {
        0x57443f
    } else {
        0xbeada7
    }
}
fn violet() -> u32 {
    if LIGHT.get() {
        0xa63d63
    } else {
        0xf88c81
    }
}
fn rule_color() -> u32 {
    if LIGHT.get() {
        0xc9bab4
    } else {
        0x453531
    }
}
pub const TOP: i32 = 102;
pub const TABS: usize = 6;
pub const TAB: usize = 100;
pub const CLOSE: usize = 200;
pub const ADD: usize = 1;
pub const BACK: usize = 2;
pub const NEXT: usize = 3;
pub const RELOAD: usize = 4;
pub const GO: usize = 5;
pub const MODE: usize = 6;
pub const STATS: usize = 7;
pub const SLEEP: usize = 8;
pub const FIND: usize = 9;
pub const PIN: usize = 10;
pub const START: usize = 11;
pub const LEFT: usize = 12;
pub const RIGHT: usize = 13;
pub const ADDRESS: usize = 14;
pub const REMOVE: usize = 15;
pub const STOP: usize = 16;
pub const SUBMIT: usize = 17;
pub const REFRESH: usize = 18;
pub const FOCUS: usize = 19;
pub const MENU: usize = 20;
pub const REOPEN: usize = 21;
pub const MARK: usize = 22;
pub const BOOKMARKS: usize = 23;
pub const HISTORY: usize = 24;
pub const CLEAR: usize = 25;
pub const ENGINE: usize = 26;
pub const PROFILE: usize = 27;
pub const THEME: usize = 28;
pub const ALL_TABS: usize = 29;
pub const CLEAR_MARKS: usize = 30;
pub const DISCARD: usize = 31;
pub const READER: usize = 32;
pub const CUSTOM: usize = 33;
pub const SESSION_MARK: usize = 34;
pub const SESSION_OPEN: usize = 35;
pub const CUSTOM_TWO: usize = 36;
pub const CUSTOM_THREE: usize = 37;
pub const RESET_MODE: usize = 38;

#[derive(Default)]
pub struct Paint {
    pub start: bool,
    pub active: usize,
    pub info: String,
    pub error: bool,
    pub office: bool,
    pub loading: bool,
    pub editing: bool,
}
thread_local! {static DISPLAY:RefCell<Paint>=RefCell::new(Paint::default());}
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub unsafe fn text(h: HWND) -> String {
    let mut b = vec![0; GetWindowTextLengthW(h).min(8192) as usize + 1];
    let n = GetWindowTextW(h, b.as_mut_ptr(), b.len() as i32);
    String::from_utf16_lossy(&b[..n as usize])
}
pub unsafe fn label(h: HWND, s: &str) {
    if text(h) != s {
        SetWindowTextW(h, wide(s).as_ptr());
    }
}
unsafe fn scale(h: HWND, n: i32) -> i32 {
    (n * GetDpiForWindow(h) as i32 + 48) / 96
}
unsafe fn font(h: HWND, size: i32, weight: i32) -> HFONT {
    CreateFontW(
        -scale(h, size),
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        wide("Segoe UI").as_ptr(),
    )
}
fn area(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
unsafe fn fill(dc: HDC, r: RECT, c: u32) {
    let b = CreateSolidBrush(c);
    FillRect(dc, &r, b);
    DeleteObject(b);
}
unsafe fn round(dc: HDC, r: RECT, c: u32, rad: i32) {
    let b = CreateSolidBrush(c);
    let old = SelectObject(dc, b);
    let p = SelectObject(dc, GetStockObject(NULL_PEN));
    RoundRect(dc, r.left, r.top, r.right, r.bottom, rad, rad);
    SelectObject(dc, p);
    SelectObject(dc, old);
    DeleteObject(b);
}
unsafe fn line(dc: HDC, pts: &[(i32, i32)], color: u32, width: i32) {
    let p = CreatePen(PS_SOLID, width, color);
    let old = SelectObject(dc, p);
    MoveToEx(dc, pts[0].0, pts[0].1, null_mut());
    for &(x, y) in &pts[1..] {
        LineTo(dc, x, y);
    }
    SelectObject(dc, old);
    DeleteObject(p);
}
#[allow(clippy::too_many_arguments)]
unsafe fn draw(h: HWND, dc: HDC, s: &str, mut r: RECT, size: i32, weight: i32, c: u32, align: u32) {
    let f = font(h, size, weight);
    let old = SelectObject(dc, f);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, c);
    DrawTextW(
        dc,
        wide(s).as_mut_ptr(),
        -1,
        &mut r,
        DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS | align,
    );
    SelectObject(dc, old);
    DeleteObject(f);
}
unsafe fn mark(dc: HDC, x: i32, y: i32, a: i32) {
    line(
        dc,
        &[(x - a, y + a), (x - a, y - a), (x + a, y + a)],
        violet(),
        (a / 2).max(2),
    );
    line(
        dc,
        &[(x + a, y + a), (x + a, y - a)],
        0xfab799,
        (a / 2).max(2),
    )
}
unsafe fn button(h: HWND, d: &DRAWITEMSTRUCT) {
    let id = d.CtlID as usize;
    let dc = d.hDC;
    let mut r = d.rcItem;
    let s = |n| scale(h, n);
    let x = r.right / 2;
    let y = r.bottom / 2;
    let (active, office, loading) = DISPLAY.with_borrow(|p| (p.active, p.office, p.loading));
    let selected = id == TAB + active || id == CLOSE + active;
    let c = if selected || id == START || d.itemState & ODS_SELECTED != 0 {
        panel()
    } else if id == MODE && office {
        0x543a32
    } else {
        surface()
    };
    fill(dc, r, if id == START { bg() } else { surface() });
    round(dc, r, c, s(12));
    if d.itemState & ODS_FOCUS != 0 || selected && id < CLOSE {
        fill(
            dc,
            area(s(6), r.bottom - s(3), r.right - s(12), s(2)),
            violet(),
        )
    }
    let ink = if selected || id == GO {
        ink_color()
    } else {
        dim()
    };
    let path = |pts: &[(i32, i32)]| {
        let pp: Vec<_> = pts.iter().map(|(a, b)| (x + s(*a), y + s(*b))).collect();
        line(dc, &pp, ink, s(2))
    };
    // Lucide line geometry translated to the centre of each native button.
    // Upstream revision and ISC/MIT notices are in THIRD_PARTY_NOTICES.md.
    match id {
        BACK => {
            path(&[(7, 0), (-7, 0)]);
            path(&[(0, -7), (-7, 0), (0, 7)])
        }
        NEXT | GO => {
            path(&[(-7, 0), (7, 0)]);
            path(&[(0, -7), (7, 0), (0, 7)])
        }
        ADD => {
            path(&[(-7, 0), (7, 0)]);
            path(&[(0, -7), (0, 7)])
        }
        RELOAD if loading => fill(dc, area(x - s(5), y - s(5), s(10), s(10)), ink),
        RELOAD => {
            let pen = CreatePen(PS_SOLID, s(2), ink);
            let old = SelectObject(dc, pen);
            Arc(
                dc,
                x - s(8),
                y - s(8),
                x + s(9),
                y + s(9),
                x + s(7),
                y - s(4),
                x + s(8),
                y,
            );
            SelectObject(dc, old);
            DeleteObject(pen);
            path(&[(7, -8), (7, -4), (3, -4)])
        }
        CLOSE.. => {
            path(&[(-5, -5), (5, 5)]);
            path(&[(-5, 5), (5, -5)])
        }
        START => {
            let t = s(22);
            let p = CreatePen(PS_SOLID, s(2), dim());
            let old = SelectObject(dc, p);
            let b = SelectObject(dc, GetStockObject(NULL_BRUSH));
            Ellipse(dc, t, y - s(8), t + s(14), y + s(6));
            SelectObject(dc, b);
            SelectObject(dc, old);
            DeleteObject(p);
            line(
                dc,
                &[(t + s(12), y + s(4)), (t + s(18), y + s(10))],
                dim(),
                s(2),
            );
            r.left = s(56);
            r.right -= s(20);
            draw(h, dc, "Поиск или адрес сайта", r, 16, 400, dim(), DT_LEFT);
            draw(h, dc, "Ctrl + L", r, 13, 600, violet(), DT_RIGHT);
        }
        _ => {
            let tab = id >= TAB;
            if tab {
                r.left += s(10);
                r.right -= s(4)
            }
            draw(
                h,
                dc,
                &text(d.hwndItem),
                r,
                13,
                if selected { 600 } else { 500 },
                if id == MODE || id == STATS {
                    violet()
                } else {
                    ink
                },
                if tab { DT_LEFT } else { DT_CENTER },
            );
        }
    }
}
unsafe fn paint(h: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(h, &mut ps);
    let mut r = RECT::default();
    GetClientRect(h, &mut r);
    let s = |n| scale(h, n);
    let w = r.right;
    let height = r.bottom;
    let x = w / 2;
    let y = (height + s(TOP)) / 2;
    DISPLAY.with_borrow(|p| {
 fill(dc,r,bg());fill(dc,area(0,0,w,s(88)),surface());
 fill(dc,area(0,s(87),w,s(1)),rule_color());
 mark(dc,s(23),s(22),s(8));
 let end=w-s(329);
 round(dc,area(s(119),s(47),end-s(119),s(35)),if p.editing{violet()}else{rule_color()},s(14));
 round(dc,area(s(120),s(48),end-s(121),s(33)),panel(),s(13));
 draw(h,dc,&p.info,area(s(14),s(87),w-s(28),s(15)),11,400,if p.error{0xa5adff}else{dim()},DT_LEFT);
 if p.start{
  mark(dc,x,y-s(116),s(21));
  draw(h,dc,"N E X O R A",area(0,y-s(81),w,s(58)),36,650,ink_color(),DT_CENTER);
  draw(h,dc,"Новая вкладка    Ctrl + T           Закрыть    Ctrl + W           Переключить    Ctrl + Tab",area(0,y+s(81),w,s(32)),14,400,dim(),DT_CENTER);
  draw(h,dc,if p.office{"OFFICE LITE     /     0.3  QA"}else{"BALANCED     /     0.3  QA"},area(0,height-s(53),w,s(26)),12,600,violet(),DT_CENTER)
 }
 });
    EndPaint(h, &ps);
}
pub unsafe extern "system" fn proc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    match m {
        n if n == WM_APP + 3 => emit(h, Event::InspectorReady),
        n if n == WM_APP + 2 => emit(h, Event::SaveError),
        WM_CLOSE => emit(h, Event::Quit),
        WM_DESTROY => PostQuitMessage(0),
        WM_SIZE | WM_MOVE => emit(h, Event::Layout),
        WM_GETMINMAXINFO => {
            let a = &mut *(l as *mut MINMAXINFO);
            a.ptMinTrackSize.x = scale(h, 780);
            a.ptMinTrackSize.y = scale(h, 500)
        }
        WM_DPICHANGED => {
            let r = *(l as *const RECT);
            SetWindowPos(
                h,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            emit(h, Event::Dpi)
        }
        WM_COMMAND => {
            let id = w & 0xffff;
            if id == ADDRESS {
                if matches!(w >> 16, 0x100 | 0x200) {
                    emit(h, Event::Focus)
                }
            } else if w >> 16 == 0 {
                emit(h, Event::Command(id))
            }
        }
        WM_TIMER => emit(h, Event::Tick(w)),
        WM_PAINT => paint(h),
        WM_ERASEBKGND => return 1,
        WM_CTLCOLOREDIT => {
            let dc = w as HDC;
            SetTextColor(dc, ink_color());
            SetBkColor(dc, panel());
            SetDCBrushColor(dc, panel());
            return GetStockObject(DC_BRUSH) as isize;
        }
        WM_DRAWITEM => {
            button(h, &*(l as *const DRAWITEMSTRUCT));
            return 1;
        }
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}
pub unsafe fn init(h: HWND) {
    for (id, name) in [
        (ADD, "Новая вкладка"),
        (MENU, "Меню"),
        (BACK, "Назад"),
        (NEXT, "Вперёд"),
        (RELOAD, "Обновить"),
        (GO, "Перейти"),
        (MODE, "Balanced"),
        (STATS, "Ресурсы"),
        (SLEEP, "Сон"),
        (PIN, "Закрепить"),
        (START, "Поиск или адрес"),
        (ADDRESS, ""),
    ]
    .into_iter()
    .chain((0..TABS).flat_map(|i| [(TAB + i, "Вкладка"), (CLOSE + i, "Закрыть")]))
    {
        let edit = id == ADDRESS;
        CreateWindowExW(
            0,
            wide(if edit { "EDIT" } else { "BUTTON" }).as_ptr(),
            wide(name).as_ptr(),
            WS_CHILD
                | WS_TABSTOP
                | if edit {
                    ES_AUTOHSCROLL as u32
                } else {
                    BS_OWNERDRAW as u32
                },
            0,
            0,
            0,
            0,
            h,
            id as _,
            null_mut(),
            null(),
        );
    }
    SendMessageW(GetDlgItem(h, ADDRESS as i32), 0x00c5, 4096, 0);
}
pub unsafe fn edit_font(h: HWND, old: HFONT) -> HFONT {
    let f = font(h, 16, 400);
    SendMessageW(GetDlgItem(h, ADDRESS as i32), WM_SETFONT, f as usize, 1);
    if !old.is_null() {
        DeleteObject(old);
    }
    f
}
pub unsafe fn arrange(app: &App) {
    let h = app.h;
    let mut r = RECT::default();
    GetClientRect(h, &mut r);
    if IsIconic(h) != 0 {
        return;
    }
    let dpi = GetDpiForWindow(h).max(96) as i32;
    let w = r.right * 96 / dpi;
    let height = r.bottom * 96 / dpi;
    let put = |id: usize, x, y, width, height, visible| {
        let a = GetDlgItem(h, id as i32);
        if visible {
            MoveWindow(
                a,
                scale(h, x),
                scale(h, y),
                scale(h, width),
                scale(h, height),
                1,
            );
        }
        ShowWindow(a, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
    };
    let tabw = ((w - 132) / app.tabs.len().min(TABS) as i32).clamp(90, 202);
    let mut x = 44;
    for i in 0..TABS {
        let visible = app.offset() + i < app.tabs.len();
        put(TAB + i, x, 5, tabw - 29, 34, visible);
        put(CLOSE + i, x + tabw - 29, 5, 26, 34, visible);
        if visible {
            x += tabw
        }
    }
    put(ADD, x, 5, 36, 34, true);
    put(MENU, w - 55, 5, 50, 34, true);
    for (id, x, w) in [
        (BACK, 8, 36),
        (NEXT, 44, 36),
        (RELOAD, 80, 36),
        (ADDRESS, 131, w - 473),
        (GO, w - 325, 36),
        (PIN, w - 287, 83),
        (SLEEP, w - 204, 46),
        (MODE, w - 156, 83),
        (STATS, w - 73, 70),
    ] {
        if id == ADDRESS {
            put(id, x, 54, w, 23, true)
        } else {
            put(id, x, 47, w, 35, true)
        }
    }
    put(
        START,
        (w - 536) / 2,
        (height + TOP) / 2 + 4,
        536,
        56,
        app.current().url.is_empty() && !app.current().reader,
    );
    if let Some(v) = &app.current().view {
        let _ = v.ctrl.SetBounds(windows::Win32::Foundation::RECT {
            left: 0,
            top: scale(h, TOP),
            right: r.right,
            bottom: r.bottom,
        });
        let _ = v.ctrl.NotifyParentWindowPositionChanged();
    }
    InvalidateRect(h, null(), 0);
}
pub unsafe fn render(app: &App) {
    let h = app.h;
    let t = app.current();
    let editing = GetFocus() == app.edit;
    DISPLAY.replace(Paint {
        active: app.index - app.offset(),
        office: app.office,
        info: format!(
            "{} / {}     {}",
            app.index + 1,
            app.tabs.len(),
            if !app.note.is_empty() {
                &app.note
            } else if t.life.state == State::Loading {
                "Загрузка…"
            } else if t.reader {
                "Локальная справка · без сети и сценариев"
            } else if t.url.is_empty() {
                "Введите адрес или поисковый запрос"
            } else {
                match t.life.state {
                    State::Discarded => "Сохранённая вкладка · F5 для загрузки",
                    State::Failed => "Ошибка загрузки · F5 для повтора",
                    State::Restoring => "Подготовка WebView2…",
                    _ if t.url.starts_with("https://") => {
                        "HTTPS · защита транспорта, не оценка сайта"
                    }
                    _ if t.url.starts_with("http://") => "HTTP · соединение без шифрования",
                    _ => "Неизвестный статус соединения",
                }
            }
        ),
        error: !app.note.is_empty(),
        start: t.url.is_empty() && !t.reader,
        loading: t.life.state == State::Loading,
        editing,
    });
    let caption = if app.note.is_empty() {
        format!(
            "NEXORA    /    QA    •    {} / {}",
            app.index + 1,
            app.tabs.len()
        )
    } else {
        format!("NEXORA    /    QA    •    {}", app.note)
    };
    label(h, &caption);
    for (i, t) in app.tabs.iter().skip(app.offset()).take(TABS).enumerate() {
        let a = GetDlgItem(h, (TAB + i) as i32);
        let title = if !t.title.is_empty() {
            t.title.as_str()
        } else if !t.url.is_empty() {
            &t.url
        } else {
            "Новая вкладка"
        };
        label(
            a,
            &format!(
                "{}{}",
                match t.life.state {
                    State::Suspended => "Сон · ",
                    State::Discarded => "↥ ",
                    _ if t.life.protection.pinned => "• ",
                    _ => "",
                },
                title
            ),
        );
        InvalidateRect(a, null(), 0);
        InvalidateRect(GetDlgItem(h, (CLOSE + i) as i32), null(), 0);
    }
    label(
        GetDlgItem(h, MODE as i32),
        if app.custom {
            "Custom"
        } else if app.office {
            "Office Lite"
        } else {
            "Balanced"
        },
    );
    label(
        GetDlgItem(h, PIN as i32),
        if t.life.protection.pinned {
            "Открепить"
        } else {
            "Закрепить"
        },
    );
    label(
        GetDlgItem(h, RELOAD as i32),
        if t.life.state == State::Loading {
            "Стоп"
        } else {
            "Обновить"
        },
    );
    if !editing && GetFocus() != GetDlgItem(h, GO as i32) {
        label(app.edit, &t.url)
    }
    arrange(app)
}
