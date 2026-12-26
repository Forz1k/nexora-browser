use super::*;
use windows_sys::Win32::{
    Graphics::Gdi::*,
    UI::Controls::{ShowScrollBar, DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_FOCUS, ODS_SELECTED},
};
thread_local! {static LIGHT:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
pub fn set_light(v: bool) {
    LIGHT.set(v);
}
thread_local! {static HIGH:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};static ACC:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};static SYSTEM_LIGHT:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
pub fn is_light() -> bool {
    LIGHT.get()
}
pub unsafe fn platform_colors() {
    use windows_sys::Win32::{
        System::Registry::*,
        UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
    };
    let mut hc = HIGHCONTRASTW {
        cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    HIGH.set(
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            (&mut hc as *mut HIGHCONTRASTW).cast(),
            0,
        ) != 0
            && hc.dwFlags & HCF_HIGHCONTRASTON != 0,
    );
    let mut v = 1u32;
    let mut len = 4;
    let ok = RegGetValueW(
        HKEY_CURRENT_USER,
        wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize").as_ptr(),
        wide("AppsUseLightTheme").as_ptr(),
        RRF_RT_REG_DWORD,
        null_mut(),
        (&mut v as *mut u32).cast(),
        &mut len,
    ) == 0;
    SYSTEM_LIGHT.set(if ok {
        v != 0
    } else {
        (GetSysColor(COLOR_WINDOW) & 255) > 128
    });
}
fn pal(dark: u32, light: u32, system: i32) -> u32 {
    if HIGH.get() {
        unsafe { GetSysColor(system) }
    } else if LIGHT.get() {
        light
    } else {
        dark
    }
}
fn bg() -> u32 {
    pal(0x17100e, 0xf9f6f5, COLOR_WINDOW)
}
fn surface() -> u32 {
    pal(0x241a17, 0xffffff, COLOR_BTNFACE)
}
fn panel() -> u32 {
    pal(0x322420, 0xf3edeb, COLOR_WINDOW)
}
fn ink_color() -> u32 {
    pal(0xebe7e5, 0x241a17, COLOR_WINDOWTEXT)
}
fn dim() -> u32 {
    pal(0xbeada7, 0x705d53, COLOR_WINDOWTEXT)
}
fn violet() -> u32 {
    const D: [u32; 6] = [0xf88c81, 0xaedc70, 0x98baff, 0xfbaabf, 0xe7d56a, 0xe7a6fa];
    const L: [u32; 6] = [0xc9464f, 0x48620c, 0x16478f, 0x921b63, 0x725700, 0x852f80];
    let i = ACC.get().min(5);
    pal(D[i], L[i], COLOR_HOTLIGHT)
}
fn rule_color() -> u32 {
    pal(0x4a3834, 0xd4cdc9, COLOR_WINDOWFRAME)
}
pub const TABS: usize = design::ROWS;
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
    pub view: Page,
    pub title: String,
    pub desc: String,
    pub sec: usize,
    pub mode: u8,
    pub width: u16,
    pub density: u8,
    pub empty_marks: bool,
}
thread_local! {static DISPLAY:RefCell<Paint>=RefCell::new(Paint::default());}
// The ID of a native button is a recycled slot, never a document identity. Capture
// the displayed TabId when Windows delivers BN_CLICKED; never resolve a stale slot later.
thread_local! {static TAB_BINDINGS:std::cell::Cell<[Option<u64>;TABS]>=const{std::cell::Cell::new([None;TABS])};}
const SITE_TOOL: usize = 412;
const TOOL_IDS: [usize; 9] = [
    BACK, NEXT, RELOAD, ADDRESS, GO, SITE_TOOL, MODE, STATS, MENU,
];
thread_local! {
    static BAR: std::cell::Cell<design::Toolbar> = Default::default();
    static MEASURED: std::cell::Cell<[i32; 4]> = const { std::cell::Cell::new([54,72,65,41]) };
    static LABEL_FONT: std::cell::Cell<HFONT> = const { std::cell::Cell::new(null_mut()) };
    static TIP_TEXT: RefCell<Vec<Vec<u16>>> = const { RefCell::new(Vec::new()) };
}
// Tooltip windows only target this shell's buttons. The retained UTF-16 strings
// outlive the tooltip HWND and contain no URL, visited title or profile information.
unsafe fn chrome_tips(h: HWND) {
    use windows_sys::Win32::UI::Controls::*;
    InitCommonControlsEx(&INITCOMMONCONTROLSEX {
        dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
        dwICC: ICC_WIN95_CLASSES,
    });
    let tips = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_NOACTIVATE,
        TOOLTIPS_CLASSW,
        null(),
        WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX,
        0,
        0,
        0,
        0,
        h,
        null_mut(),
        null_mut(),
        null(),
    );
    if tips.is_null() {
        return;
    }
    TIP_TEXT.with_borrow_mut(|strings| {
        for (id, name) in [
            (BACK, "Назад"),
            (NEXT, "Вперёд"),
            (RELOAD, "Обновить / остановить"),
            (GO, "Перейти"),
            (SITE_TOOL, "О сайте"),
            (MODE, "Режим ресурсов (Ctrl+M)"),
            (STATS, "Центр ресурсов (Ctrl+I)"),
            (MENU, "Меню браузера"),
        ] {
            strings.push(wide(name));
            let mut item = TTTOOLINFOW {
                cbSize: std::mem::size_of::<TTTOOLINFOW>() as u32,
                uFlags: TTF_IDISHWND | TTF_SUBCLASS,
                hwnd: h,
                uId: GetDlgItem(h, id as i32) as usize,
                lpszText: strings.last_mut().unwrap().as_mut_ptr(),
                ..Default::default()
            };
            SendMessageW(
                tips,
                TTM_ADDTOOLW,
                0,
                (&mut item as *mut TTTOOLINFOW) as isize,
            );
        }
    });
}
fn bound_id(slot: usize) -> Option<u64> {
    TAB_BINDINGS.get().get(slot).copied().flatten()
}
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
    if id == LIST {
        if d.itemID == u32::MAX {
            return;
        }
        let row = d.itemID as usize;
        let n = SendMessageW(d.hwndItem, LB_GETTEXTLEN, row, 0);
        if !(0..=8192).contains(&n) {
            return;
        }
        let mut buf = vec![0u16; n as usize + 1];
        SendMessageW(d.hwndItem, LB_GETTEXT, row, buf.as_mut_ptr() as isize);
        let picked = d.itemState & ODS_SELECTED != 0;
        fill(dc, r, if picked { surface() } else { panel() });
        if picked {
            fill(
                dc,
                area(r.left, r.top + s(4), s(3), r.bottom - r.top - s(8)),
                violet(),
            );
        }
        if d.itemState & ODS_FOCUS != 0 {
            DrawFocusRect(dc, &r);
        }
        r.left += s(10);
        r.right -= s(6);
        draw(
            h,
            dc,
            &String::from_utf16_lossy(&buf[..n as usize]),
            r,
            14,
            if picked { 600 } else { 400 },
            ink_color(),
            DT_LEFT,
        );
        return;
    }
    if (SUMMARY..SUMMARY + 4).contains(&id) {
        fill(dc, r, bg());
        round(dc, r, surface(), s(10));
        let words = text(d.hwndItem);
        let (heading, value) = words.split_once(": ").unwrap_or(("", &words));
        let split = (r.bottom * 2 / 5).max(s(15));
        let x = s(11);
        draw(
            h,
            dc,
            heading,
            area(x, 0, r.right - x - s(3), split),
            11,
            500,
            dim(),
            DT_LEFT,
        );
        draw(
            h,
            dc,
            value,
            area(x, split - s(1), r.right - x - s(3), r.bottom - split),
            16,
            600,
            if id == SUMMARY { violet() } else { ink_color() },
            DT_LEFT,
        );
        return;
    }
    if id == FILTER_LABEL {
        fill(dc, r, bg());
        draw(h, dc, &text(d.hwndItem), r, 13, 550, dim(), DT_LEFT);
        return;
    }
    if (ACTION..ACTION + ACTIONS).contains(&id) && DISPLAY.with_borrow(|p| p.view == Page::Settings)
    {
        let copy = text(d.hwndItem);
        if let Some((name, description)) = copy.split_once('\n') {
            fill(dc, r, bg());
            round(dc, r, surface(), s(10));
            let inset = s(10);
            let name_h = (r.bottom * 53 / 100).max(s(16));
            draw(
                h,
                dc,
                name,
                area(inset, 0, r.right - 2 * inset, name_h),
                14,
                600,
                ink_color(),
                DT_LEFT,
            );
            draw(
                h,
                dc,
                description,
                area(inset, name_h, r.right - 2 * inset, r.bottom - name_h),
                12,
                400,
                dim(),
                DT_LEFT,
            );
            if d.itemState & ODS_FOCUS != 0 {
                DrawFocusRect(dc, &r);
            }
            return;
        }
    }
    let x = r.right / 2;
    let y = r.bottom / 2;
    let (active, office, loading) = DISPLAY.with_borrow(|p| (p.active, p.office, p.loading));
    let selected = DISPLAY.with_borrow(|p| p.view == Page::Settings && id == SECTION + p.sec)
        || id == TAB.saturating_add(active)
        || id == CLOSE.saturating_add(active);
    let c = if HIGH.get() {
        surface()
    } else if selected || id == START || d.itemState & ODS_SELECTED != 0 || id == MODE && office {
        panel()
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
        SITE_TOOL if BAR.get().icons => {
            path(&[
                (-6, -6),
                (0, -8),
                (6, -6),
                (6, 0),
                (4, 4),
                (0, 7),
                (-4, 4),
                (-6, 0),
                (-6, -6),
            ]);
        }
        MODE if BAR.get().icons => {
            path(&[(-7, 4), (-2, -5), (2, 2), (7, -4)]);
        }
        STATS if BAR.get().icons => {
            for (dx, top) in [(-6, 0), (0, -6), (6, -2)] {
                path(&[(dx, top), (dx, 6)])
            }
        }
        MENU if BAR.get().icons => {
            for dy in [-5, 0, 5] {
                path(&[(-7, dy), (7, dy)])
            }
        }
        ACTION if DISPLAY.with_borrow(|p| p.view == Page::Resources) => {
            round(
                dc,
                r,
                if HIGH.get() {
                    GetSysColor(COLOR_HIGHLIGHT)
                } else {
                    violet()
                },
                s(8),
            );
            draw(
                h,
                dc,
                &text(d.hwndItem),
                r,
                13,
                600,
                if HIGH.get() {
                    GetSysColor(COLOR_HIGHLIGHTTEXT)
                } else {
                    bg()
                },
                DT_CENTER,
            );
            if d.itemState & ODS_FOCUS != 0 {
                DrawFocusRect(dc, &r);
            }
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
        n if (CLOSE..CLOSE + TABS).contains(&n) => {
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
            if r.right - r.left > s(216) {
                draw(h, dc, "Ctrl + L", r, 13, 600, violet(), DT_RIGHT);
            }
        }
        _ => {
            let tab = (TAB..TAB + TABS).contains(&id);
            if tab && DISPLAY.with_borrow(|p| p.mode == 2) {
                let pos = GetPropW(d.hwndItem, wide("NEXORA.LogicalTabIndex").as_ptr()) as usize;
                draw(
                    h,
                    dc,
                    &format!("{pos:02}"),
                    r,
                    14,
                    if selected { 700 } else { 500 },
                    if selected { violet() } else { dim() },
                    DT_CENTER,
                );
                return;
            }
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
    DISPLAY.with_borrow(|p| {
        let dpi = GetDpiForWindow(h).max(96) as i32;
        let g = design::layout(w * 96 / dpi, height * 96 / dpi, p.mode, p.width, p.density);
        let side = s(g.side);
        let top = s(g.web.y);
        let mid = side + (w - side) / 2;
        fill(dc, r, bg());
        fill(dc, area(0, 0, w, s(g.status)), surface());
        if side > 0 {
            fill(dc, area(0, 0, side, height), surface());
            fill(dc, area(side - s(1), 0, s(1), height), rule_color());
        }
        mark(dc, s(23), s(22), s(8));
        let field = BAR.get().field;
        if field.w > 0 {
            let frame = area(
                s(field.x),
                s(field.y),
                s(field.x + field.w) - s(field.x),
                s(field.y + field.h) - s(field.y),
            );
            round(
                dc,
                frame,
                if p.editing { violet() } else { rule_color() },
                s(12),
            );
            round(
                dc,
                RECT {
                    left: frame.left + s(1),
                    top: frame.top + s(1),
                    right: frame.right - s(1),
                    bottom: frame.bottom - s(1),
                },
                panel(),
                s(11),
            );
        }
        fill(dc, area(side, s(g.status), w - side, s(1)), rule_color());
        draw(
            h,
            dc,
            &p.info,
            area(side + s(16), s(g.status + 1), w - side - s(28), s(16)),
            11,
            400,
            if p.error { violet() } else { dim() },
            DT_LEFT,
        );
        if p.view != Page::Document {
            draw(
                h,
                dc,
                &p.title,
                area(side + s(24), top + s(8), w - side - s(125), s(36)),
                24,
                620,
                ink_color(),
                DT_LEFT,
            );
            draw(
                h,
                dc,
                &p.desc,
                area(side + s(24), top + s(45), w - side - s(48), s(22)),
                13,
                400,
                dim(),
                DT_LEFT,
            );
        } else if p.start {
            let y = top + (height - top) / 2;
            let row = area(side + s(14), y - s(123), w - side - s(28), s(25));
            mark(dc, mid, y - s(149), s(14));
            draw(
                h,
                dc,
                "N E X O R A   /   B R O W S E R",
                row,
                12,
                620,
                violet(),
                DT_CENTER,
            );
            draw(
                h,
                dc,
                "Новая вкладка",
                area(side + s(14), y - s(99), w - side - s(28), s(48)),
                32,
                620,
                ink_color(),
                DT_CENTER,
            );
            draw(
                h,
                dc,
                if p.empty_marks {
                    "Быстрые ссылки появятся здесь, когда вы добавите закладки."
                } else {
                    "БЫСТРЫЕ ССЫЛКИ"
                },
                area(side + s(8), y + s(37), w - side - s(16), s(22)),
                13,
                400,
                dim(),
                DT_CENTER,
            );
            if height - top > s(435) {
                draw(
                    h,
                    dc,
                    if p.office {
                        "OFFICE LITE    /    ЛОКАЛЬНЫЙ СТАРТ"
                    } else {
                        "BALANCED    /    ЛОКАЛЬНЫЙ СТАРТ"
                    },
                    area(side, height - s(41), w - side, s(25)),
                    11,
                    600,
                    violet(),
                    DT_CENTER,
                );
            }
        }
    });
    EndPaint(h, &ps);
}
pub unsafe extern "system" fn proc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    match m {
        n if n == WM_APP + 4 => emit(h, Event::ExportResult(w != 0)),
        n if n == WM_APP + 3 => emit(h, Event::InspectorReady(w as u32)),
        n if n == WM_APP + 2 => emit(h, Event::SaveError),
        WM_CLOSE => emit(h, Event::Quit),
        WM_DESTROY => {
            let f = LABEL_FONT.replace(null_mut());
            if !f.is_null() {
                DeleteObject(f);
            }
            PostQuitMessage(0)
        }
        WM_SYSCOLORCHANGE | WM_THEMECHANGED | WM_SETTINGCHANGE => {
            platform_colors();
            emit(h, Event::Focus);
        }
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
            let tab_slot = if (TAB..TAB + TABS).contains(&id) {
                Some((id - TAB, false))
            } else if (CLOSE..CLOSE + TABS).contains(&id) {
                Some((id - CLOSE, true))
            } else {
                None
            };
            if let Some((slot, close)) = tab_slot {
                let child = GetDlgItem(h, id as i32);
                if (w >> 16) == 0
                    && !child.is_null()
                    && (l == 0 || l as HWND == child)
                    && IsWindowVisible(child) != 0
                {
                    if let Some(id) = bound_id(slot) {
                        emit(h, Event::BoundTab(id, close));
                    }
                }
            } else if id == ADDRESS {
                if matches!(w >> 16, 0x100 | 0x200) {
                    emit(h, Event::Focus)
                }
            } else if id == SEARCH && w >> 16 == 0x300 {
                emit(h, Event::Command(REFILTER));
            } else if id == LIST {
                if w >> 16 == LBN_DBLCLK as usize {
                    emit(h, Event::Command(OPEN_ROW));
                }
            } else if w >> 16 == 0 {
                emit(h, Event::Command(id))
            }
        }
        WM_TIMER => emit(h, Event::Tick(w)),
        WM_PAINT => paint(h),
        WM_ERASEBKGND => return 1,
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORSTATIC => {
            let dc = w as HDC;
            SetTextColor(dc, ink_color());
            SetBkColor(dc, panel());
            SetDCBrushColor(dc, panel());
            return GetStockObject(DC_BRUSH) as isize;
        }
        WM_MEASUREITEM if w == LIST => {
            (*(l as *mut MEASUREITEMSTRUCT)).itemHeight = scale(h, 30) as u32;
            return 1;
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
    platform_colors();
    for (id, name) in [
        (ADD, "Новая вкладка"),
        (MENU, "Меню"),
        (SITE_TOOL, "О сайте"),
        (DIAG_TOGGLE, "Показать диагностику"),
        (COPY_REPORT, "Копировать отчёт"),
        (SECTION_PICK, "Выбрать раздел"),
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
        (SEARCH, ""),
        (REPORT, ""),
        (LIST, ""),
        (FILTER_LABEL, "Фильтр списка"),
        (EXIT_PAGE, "К странице"),
        (STRIP_PREV, "‹"),
        (STRIP_NEXT, "›"),
        (TAB_SEARCH, "Вкладки"),
        (SETTINGS, "Настройки"),
        (BOOKMARKS, "Закладки"),
        (QUICK1, "Закладка"),
        (QUICK2, "Закладка"),
        (QUICK3, "Закладка"),
    ]
    .into_iter()
    .chain((0..4).map(|i| (SUMMARY + i, "")))
    .chain((0..ACTIONS).map(|i| (ACTION + i, "Действие")))
    .chain((0..7).map(|i| (SECTION + i, section_name(i))))
    .chain((0..TABS).flat_map(|i| [(TAB + i, "Вкладка"), (CLOSE + i, "Закрыть")]))
    {
        let edit = matches!(id, ADDRESS | SEARCH | REPORT);
        let caption = id == FILTER_LABEL || (SUMMARY..SUMMARY + 4).contains(&id);
        CreateWindowExW(
            0,
            wide(if edit {
                "EDIT"
            } else if id == LIST {
                "LISTBOX"
            } else if caption {
                "STATIC"
            } else {
                "BUTTON"
            })
            .as_ptr(),
            wide(name).as_ptr(),
            WS_CHILD
                | WS_CLIPSIBLINGS
                | if caption { 0 } else { WS_TABSTOP }
                | if caption {
                    13 /* SS_OWNERDRAW */
                } else if id == REPORT {
                    WS_VSCROLL | ES_MULTILINE as u32 | ES_READONLY as u32 | ES_AUTOVSCROLL as u32
                } else if id == LIST {
                    WS_VSCROLL
                        | LBS_NOTIFY as u32
                        | LBS_NOINTEGRALHEIGHT as u32
                        | LBS_HASSTRINGS as u32
                        | LBS_OWNERDRAWFIXED as u32
                } else if edit {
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
    chrome_tips(h);
    SendMessageW(GetDlgItem(h, ADDRESS as i32), 0x00c5, 4096, 0);
    SendMessageW(GetDlgItem(h, SEARCH as i32), 0x00c5, 120, 0);
    SendMessageW(
        GetDlgItem(h, SEARCH as i32),
        windows_sys::Win32::UI::Controls::EM_SETCUEBANNER,
        1,
        wide("Поиск по списку").as_ptr() as isize,
    );
}
pub unsafe fn edit_font(h: HWND, old: HFONT) -> HFONT {
    // Geometry and owner drawing share Segoe UI 13 DIP / weight 500. Measure
    // localized label advances with that exact font, not character counts.
    let toolbar_font = font(h, 13, 500);
    let dc = GetDC(h);
    if !toolbar_font.is_null() && !dc.is_null() {
        let prev = SelectObject(dc, toolbar_font);
        let dpi = GetDpiForWindow(h).max(96) as i32;
        let width = |s: &str| {
            let content = wide(s);
            let mut size = SIZE::default();
            if GetTextExtentPoint32W(dc, content.as_ptr(), (content.len() - 1) as i32, &mut size)
                != 0
            {
                (size.cx * 96 + dpi - 1) / dpi
            } else {
                96
            }
        };
        MEASURED.set([
            width("О сайте"),
            ["Office Lite", "Balanced", "Custom"]
                .iter()
                .map(|n| width(n))
                .max()
                .unwrap_or(72),
            width("Ресурсы"),
            width("Меню"),
        ]);
        SelectObject(dc, prev);
        for id in [SITE_TOOL, MODE, STATS, MENU] {
            SendMessageW(
                GetDlgItem(h, id as i32),
                WM_SETFONT,
                toolbar_font as usize,
                1,
            );
        }
        let prev = LABEL_FONT.replace(toolbar_font);
        if !prev.is_null() {
            DeleteObject(prev);
        }
    } else if !toolbar_font.is_null() {
        DeleteObject(toolbar_font);
    }
    if !dc.is_null() {
        ReleaseDC(h, dc);
    }
    let f = font(h, 16, 400);
    for id in [ADDRESS, SEARCH, LIST, REPORT] {
        SendMessageW(GetDlgItem(h, id as i32), WM_SETFONT, f as usize, 1);
    }
    if !old.is_null() {
        DeleteObject(old);
    }
    f
}
pub unsafe fn geometry(app: &App) -> design::Layout {
    let mut r = RECT::default();
    GetClientRect(app.h, &mut r);
    let dpi = GetDpiForWindow(app.h).max(96) as i32;
    let p = &app.prefs.appearance;
    design::layout(
        r.right * 96 / dpi,
        r.bottom * 96 / dpi,
        p.layout,
        p.width,
        p.density,
    )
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
    let g = geometry(app);
    let page = app.native.page;
    let offset = app.offset();
    let put = |id: usize, x, y, width, height_dip, show: bool| {
        let a = GetDlgItem(h, id as i32);
        let b = design::Box2::new(x, y, width, height_dip).clipped(w, height);
        let show = show && b.w > 0 && b.h > 0;
        if show {
            SetWindowPos(
                a,
                null_mut(),
                scale(h, b.x),
                scale(h, b.y),
                scale(h, b.x + b.w) - scale(h, b.x),
                scale(h, b.y + b.h) - scale(h, b.y),
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS,
            );
        }
        if (IsWindowVisible(a) != 0) != show {
            ShowWindow(a, if show { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    };
    let n = (app.tabs.len() - offset).min(g.count);
    let v = g.side > 0;
    let tight = app.prefs.appearance.layout == 2;
    let scroll = app.tabs.len() > g.count;
    let tw = ((w - if scroll { 236 } else { 174 }) / n.max(1) as i32).clamp(48, 198);
    // A native client can associate a recycled visible tab with logical order without
    // disclosing any private title/URL. Opaque handles are not pointers; zero means absent.
    TAB_BINDINGS.set(std::array::from_fn(|slot| {
        if slot < n {
            app.tabs.get(offset + slot).map(|t| t.id)
        } else {
            None
        }
    }));
    let index_property = wide("NEXORA.LogicalTabIndex");
    for i in 0..TABS {
        let visible = i < n;
        let child = GetDlgItem(h, (TAB + i) as i32);
        let index = if visible { offset + i + 1 } else { 0 };
        if GetPropW(child, index_property.as_ptr()) as usize != index {
            if index == 0 {
                RemovePropW(child, index_property.as_ptr());
            } else {
                SetPropW(child, index_property.as_ptr(), index as HANDLE);
            }
        }
        let (x, y, width) = if v {
            (6, 80 + i as i32 * (g.row + 4), g.side - 12)
        } else {
            (43 + i as i32 * tw, 4, tw)
        };
        let close = visible && !tight;
        put(
            TAB + i,
            x,
            y,
            if tight { width } else { width - 28 },
            g.row,
            visible,
        );
        put(CLOSE + i, x + width - 28, y, 28, g.row, close);
    }
    if v {
        put(ADD, 5, 43, if tight { 46 } else { g.side - 12 }, 32, true);
        put(TAB_SEARCH, 45, 5, g.side - 52, 32, !tight);
        put(
            STRIP_PREV,
            4,
            height - 43,
            if tight { 23 } else { 36 },
            34,
            scroll,
        );
        put(
            STRIP_NEXT,
            if tight { 28 } else { 42 },
            height - 43,
            if tight { 24 } else { 36 },
            34,
            scroll,
        );
    } else {
        let x = 43 + n as i32 * tw;
        put(ADD, x, 4, 34, g.row, true);
        put(TAB_SEARCH, w - 94, 4, 86, g.row, true);
        put(STRIP_PREV, x + 34, 4, 28, g.row, scroll);
        put(STRIP_NEXT, x + 63, 4, 28, g.row, scroll);
    }
    let toolbar = design::toolbar(g, w, MEASURED.get());
    let saved = BAR.replace(toolbar);
    for (i, id) in TOOL_IDS.into_iter().enumerate() {
        let b = toolbar.slots[i];
        if b.w == 0 && GetFocus() == GetDlgItem(h, id as i32) {
            SetFocus(GetDlgItem(h, MENU as i32));
        }
        put(id, b.x, b.y, b.w, b.h, b.w > 0);
        if saved.icons != toolbar.icons {
            InvalidateRect(GetDlgItem(h, id as i32), null(), 1);
        }
    }
    put(PIN, 0, 0, 0, 0, false);
    put(SLEEP, 0, 0, 0, 0, false);
    let left = g.web.x;
    let top = g.web.y;
    let cw = g.web.w;
    let ch = g.web.h;
    let middle = top + ch / 2;
    let home = page == Page::Document && app.current().url.is_empty() && !app.current().reader;
    let boxw = (cw - 40).clamp(0, 544);
    let home_x = left + (cw - boxw) / 2;
    put(START, home_x, middle - 36, boxw, 50, home);
    for (i, id) in [QUICK1, QUICK2, QUICK3].into_iter().enumerate() {
        let width = boxw / 3;
        let link = app.prefs.bookmarks.iter().rev().nth(i);
        if let Some(link) = link {
            label(GetDlgItem(h, id as i32), &design::chrome_label(link));
        }
        put(
            id,
            home_x + i as i32 * width,
            middle + 65,
            width - 4,
            32,
            home && link.is_some(),
        );
    }
    put(SETTINGS, home_x, middle + 106, boxw / 2 - 3, 34, home);
    put(
        BOOKMARKS,
        home_x + boxw / 2 + 3,
        middle + 106,
        boxw / 2 - 3,
        34,
        home,
    );
    put(
        EXIT_PAGE,
        left + cw - 110,
        top + 12,
        96,
        34,
        page != Page::Document,
    );
    let settings = page == Page::Settings;
    let contained = page != Page::Document;
    let resources = page == Page::Resources;
    let narrow_settings = settings && (cw < 600 || ch < 350);
    let navw = if cw > 740 { 190 } else { 161 };
    let small = ch < 460;
    let tab_height = if small { 29 } else { 36 };
    for i in 0..7 {
        put(
            SECTION + i,
            left + 16,
            top + 74 + i as i32 * (tab_height + 2),
            navw,
            tab_height,
            settings && !narrow_settings,
        );
    }
    put(
        SECTION_PICK,
        left + 12,
        top + 68,
        (cw - 24).clamp(0, 320),
        32,
        narrow_settings,
    );
    let px = left
        + if settings && !narrow_settings {
            navw + 30
        } else {
            12
        };
    let pw = (left + cw - px - 12).max(0);
    let acts = actions(app);
    let actions_top = top + if narrow_settings { 108 } else { 76 };
    let setting_info = settings && matches!(app.native.section, 4..=6);
    let bottom = top + ch - 8;
    let remain = (bottom - actions_top).max(0);
    let cols = if settings {
        if pw >= 640 || (remain < 370 && pw >= 330) {
            2
        } else {
            1
        }
    } else if pw >= 720 {
        4
    } else if pw >= 430 {
        3
    } else {
        2
    };
    let rows = acts.len().div_ceil(cols) as i32;
    let info_h = if setting_info {
        (remain - rows * 48 - 6).clamp(32, if app.native.section == 4 { 124 } else { 82 })
    } else {
        0
    };
    let row_h = if settings {
        ((remain - info_h - 6) / rows.max(1) - 4).clamp(25, 60)
    } else if small {
        30
    } else {
        36
    };
    let action_h = rows * (row_h + 4);
    let diag_h = if resources && app.native.diagnostics {
        ((remain - 120 - action_h - 38) / 2).clamp(42, 120)
    } else {
        0
    };
    let filter_top = if resources {
        actions_top + if small { 50 } else { 58 }
    } else {
        actions_top
    };
    let action_top = if settings {
        actions_top + info_h + if info_h > 0 { 6 } else { 0 }
    } else {
        bottom - action_h - if resources { 38 + diag_h } else { 0 }
    };
    for i in 0..ACTIONS {
        let width = pw / cols as i32;
        put(
            ACTION + i,
            px + (i % cols) as i32 * width,
            action_top + (i / cols) as i32 * (row_h + 4),
            width - 4,
            row_h,
            contained && i < acts.len(),
        );
    }
    // Values come from the completed owned-process sample, never an estimate per tab.
    if resources {
        let resident = app
            .native
            .report
            .lines()
            .find_map(|l| l.strip_prefix("Частная резидентная память: "))
            .unwrap_or(if app.inspecting {
                "Замер…"
            } else {
                "Нет замера"
            });
        let cards = [
            ("Память (USS)", resident.to_owned()),
            (
                "Открыто WebView",
                app.tabs
                    .iter()
                    .filter(|t| t.view.is_some())
                    .count()
                    .to_string(),
            ),
            (
                "Защищено от выгрузки",
                app.tabs
                    .iter()
                    .filter(|t| t.view.is_some() && !t.reader)
                    .count()
                    .to_string(),
            ),
            (
                "Выгружено",
                app.tabs
                    .iter()
                    .filter(|t| t.life.state == State::Discarded)
                    .count()
                    .to_string(),
            ),
        ];
        let n = if pw >= 640 { 4 } else { 2 };
        for (i, (name, value)) in cards.iter().enumerate() {
            label(
                GetDlgItem(h, (SUMMARY + i) as i32),
                &format!("{name}: {value}"),
            );
            let width = pw / n;
            put(
                SUMMARY + i,
                px + i as i32 * width,
                actions_top,
                width - 6,
                if small { 43 } else { 51 },
                (i as i32) < n,
            );
        }
    } else {
        for i in 0..4 {
            put(SUMMARY + i, 0, 0, 0, 0, false);
        }
    }
    let searchable = contained && !settings;
    let labelw = if small { 91 } else { 110 };
    put(FILTER_LABEL, px, filter_top, labelw, 30, searchable);
    put(SEARCH, px + labelw, filter_top, pw - labelw, 30, searchable);
    let empty = empty_rows() && matches!(page, Page::Bookmarks | Page::History | Page::Tabs);
    let list_y = filter_top + if resources { 36 } else { 73 };
    put(
        LIST,
        px,
        list_y,
        pw,
        (action_top - list_y - 6).max(0),
        searchable && !empty,
    );
    let half = pw / 2;
    let toggle_y = bottom - 32 - diag_h;
    put(
        DIAG_TOGGLE,
        px,
        toggle_y,
        if app.native.diagnostics {
            half - 3
        } else {
            pw.min(240)
        },
        30,
        resources,
    );
    put(
        COPY_REPORT,
        px + half,
        toggle_y,
        pw - half,
        30,
        resources && app.native.diagnostics,
    );
    let (report_y, report_h, show_report) = if resources {
        (bottom - diag_h, diag_h, app.native.diagnostics)
    } else if settings {
        (actions_top, info_h, setting_info)
    } else {
        (filter_top + 36, if empty { 65 } else { 32 }, contained)
    };
    put(REPORT, px, report_y, pw, report_h, show_report);
    if show_report {
        ShowScrollBar(
            GetDlgItem(h, REPORT as i32),
            SB_VERT,
            (resources || setting_info).into(),
        );
    }
    if let Some(view) = &app.current().view {
        let _ = view.ctrl.SetBounds(windows::Win32::Foundation::RECT {
            left: scale(h, g.web.x),
            top: scale(h, g.web.y),
            right: r.right,
            bottom: r.bottom,
        });
        let _ = view.ctrl.NotifyParentWindowPositionChanged();
    }
    InvalidateRect(h, null(), 0);
}
thread_local! {static DRAG:std::cell::Cell<Option<(u64,i32,i32)>>=const{std::cell::Cell::new(None)};}
pub unsafe fn tab_input(app: &mut App, m: &MSG) -> bool {
    if !matches!(
        m.message,
        WM_MOUSEWHEEL
            | WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_MBUTTONUP
            | WM_RBUTTONUP
            | WM_CANCELMODE
            | WM_CAPTURECHANGED
    ) {
        return false;
    }
    if matches!(m.message, WM_CANCELMODE | WM_CAPTURECHANGED) {
        DRAG.set(None);
        return false;
    }
    let hit = WindowFromPoint(m.pt);
    let raw = GetDlgCtrlID(hit);
    let slot = if GetParent(hit) == app.h && raw >= TAB as i32 && raw < (TAB + TABS) as i32 {
        Some(raw as usize - TAB)
    } else {
        None
    };
    let id = slot.and_then(bound_id);
    if m.message == WM_LBUTTONUP {
        if let Some((from, x, y)) = DRAG.take() {
            ReleaseCapture();
            if let Some(to) = id {
                if (m.pt.x - x).abs() + (m.pt.y - y).abs() >= 5 && from != to {
                    app.move_tab(from, to);
                } else if to == from {
                    if let Some(i) = app.locate(from) {
                        app.select(i);
                    }
                }
            }
            return true;
        }
    }
    let Some(id) = id else { return false };
    match m.message {
        WM_MOUSEWHEEL => {
            app.command(if (m.wParam >> 16) as i16 > 0 {
                STRIP_PREV
            } else {
                STRIP_NEXT
            });
        }
        WM_LBUTTONDOWN => {
            SetFocus(hit);
            SetCapture(hit);
            DRAG.set(Some((id, m.pt.x, m.pt.y)));
        }
        WM_MBUTTONUP => {
            if let Some(i) = app.locate(id) {
                app.close(i);
            }
        }
        WM_RBUTTONUP => {
            let opts = [
                "Выбрать",
                "Закрыть",
                "Переместить раньше",
                "Переместить позже",
            ]
            .map(String::from);
            let choice = app.choose(&opts);
            if let Some(i) = app.locate(id) {
                match choice {
                    Some(0) => app.select(i),
                    Some(1) => app.close(i),
                    Some(2) => app.move_tab(id, app.tabs[i.saturating_sub(1)].id),
                    Some(3) => app.move_tab(id, app.tabs[(i + 1).min(app.tabs.len() - 1)].id),
                    _ => (),
                }
            }
        }
        _ => return false,
    }
    true
}
pub unsafe fn render(app: &App) {
    let h = app.h;
    let t = app.current();
    let editing = GetFocus() == app.edit;
    let ap = &app.prefs.appearance;
    let light = if ap.theme == 2 {
        SYSTEM_LIGHT.get()
    } else {
        ap.theme == 1
    };
    set_light(light);
    ACC.set(ap.accent as usize);
    let (heading, subtitle) = title(app);
    DISPLAY.replace(Paint {
        view: app.native.page,
        title: heading.into(),
        desc: subtitle.into(),
        sec: app.native.section,
        mode: ap.layout,
        width: ap.width,
        density: ap.density,
        empty_marks: app.prefs.bookmarks.is_empty(),
        active: app.index.checked_sub(app.offset()).unwrap_or(usize::MAX),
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
                design::chrome_label(title)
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
    panels::refresh(app);
    arrange(app)
}
