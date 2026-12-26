#![windows_subsystem = "windows"]
mod engine;
mod metrics;
mod ui;
use browser_core::{address, Lifecycle, Pressure, Session, State, MAX_TABS};
use engine::{Controller, Environment, View};
use std::{
    cell::RefCell,
    collections::VecDeque,
    fs::{self, File},
    path::PathBuf,
    ptr::{null, null_mut},
    time::Instant,
};
use ui::*;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2_3, COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
};
use windows::core::HSTRING;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::DwmSetWindowAttribute, Gdi::DeleteObject},
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

enum Event {
    Layout,
    Dpi,
    Focus,
    Quit,
    Tick(usize),
    Command(usize),
    Environment(Option<Environment>),
    Ready(u64, Option<Controller>),
    Started(u64, u64),
    Done(u64, u64, bool),
    Source(u64, String),
    Title(u64, String),
    Notice(u64, &'static str),
    Slept(u64, u64, bool),
    Crash(u64, bool),
}
thread_local! {static QUEUE:RefCell<VecDeque<Event>>=const{RefCell::new(VecDeque::new())};}
fn emit(h: HWND, e: Event) {
    QUEUE.with_borrow_mut(|q| q.push_back(e));
    unsafe {
        PostMessageW(h, WM_APP + 1, 0, 0);
    }
}
fn shortcut(k: u32, ctrl: bool, alt: bool, shift: bool) -> Option<usize> {
    if ctrl {
        return match k {
            76 => Some(FIND),
            84 => Some(ADD),
            87 => Some(REMOVE),
            82 => Some(REFRESH),
            9 => Some(if shift { LEFT } else { RIGHT }),
            77 => Some(MODE),
            68 => Some(PIN),
            73 => Some(STATS),
            _ => None,
        };
    }
    if alt {
        return match k {
            37 => Some(BACK),
            39 => Some(NEXT),
            _ => None,
        };
    }
    match k {
        116 => Some(REFRESH),
        27 => Some(STOP),
        117 => Some(FIND),
        _ => None,
    }
}

struct Tab {
    id: u64,
    url: String,
    title: String,
    life: Lifecycle,
    view: Option<View>,
    creating: bool,
    nav: u64,
}
impl Tab {
    fn new(id: u64, url: String) -> Self {
        let mut life = Lifecycle::default();
        if !url.is_empty() {
            life.transition(State::Discarded)
        }
        Self {
            id,
            url,
            title: String::new(),
            life,
            view: None,
            creating: false,
            nav: 0,
        }
    }
}
struct App {
    h: HWND,
    edit: HWND,
    tabs: Vec<Tab>,
    index: usize,
    serial: u64,
    office: bool,
    pressure: Pressure,
    env: Option<Environment>,
    starting: bool,
    profile: PathBuf,
    note: String,
    clock: Instant,
}
impl App {
    fn current(&self) -> &Tab {
        &self.tabs[self.index]
    }
    fn offset(&self) -> usize {
        self.index / TABS * TABS
    }
    fn locate(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }
    fn unique(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }
    fn hwnd(&self) -> windows::Win32::Foundation::HWND {
        windows::Win32::Foundation::HWND(self.h)
    }
    unsafe fn dirty(&self) {
        SetTimer(self.h, 1, 700, None);
    }
    fn save(&mut self) {
        let s = Session {
            urls: self
                .tabs
                .iter()
                .filter(|t| !t.url.is_empty())
                .map(|t| t.url.clone())
                .collect(),
            office: self.office,
        };
        if s.save(&self.profile.join("session.json")).is_err() {
            self.note = "Не удалось сохранить сессию".into()
        }
    }
    unsafe fn policy(&mut self) {
        let minimized = IsIconic(self.h) != 0;
        for (i, t) in self.tabs.iter().enumerate() {
            if let Some(v) = &t.view {
                let low = (self.office || self.pressure.low)
                    && !t.life.protection.pinned
                    && i != self.index;
                if v.show(i == self.index && !minimized, low).is_err() {
                    self.note = "Управление памятью недоступно".into()
                }
            }
        }
    }
    unsafe fn retry(&mut self, i: usize) {
        if self.tabs[i].creating || self.tabs[i].url.is_empty() {
            return;
        }
        self.tabs[i].life.transition(State::Restoring);
        if let Some(env) = &self.env {
            self.tabs[i].creating = true;
            if engine::create(self.hwnd(), env, self.tabs[i].id).is_err() {
                emit(self.h, Event::Ready(self.tabs[i].id, None))
            }
        } else if !self.starting {
            self.starting = true;
            if engine::start(self.hwnd(), &self.profile.join("web").to_string_lossy()).is_err() {
                emit(self.h, Event::Environment(None))
            }
        }
    }
    unsafe fn navigate(&mut self, i: usize) {
        let t = &mut self.tabs[i];
        if let Some(v) = &t.view {
            t.life.transition(State::Loading);
            if v.web.Navigate(&HSTRING::from(&t.url)).is_err() {
                t.life.transition(State::Failed);
                self.note = "Не удалось открыть адрес".into();
            }
        } else {
            self.retry(i)
        }
    }
    unsafe fn select(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        self.note.clear();
        if let Some(old) = self.tabs.get_mut(self.index) {
            if old.life.state == State::Active {
                old.life.transition(State::Background)
            }
        }
        self.index = i;
        let t = &mut self.tabs[i];
        if matches!(t.life.state, State::Suspended | State::Background) {
            t.life.transition(State::Active)
        }
        SetFocus(self.h);
        label(self.edit, &t.url);
        if t.life.state == State::Discarded {
            self.retry(i)
        }
        self.policy();
        if let Some(v) = &self.current().view {
            let _ = v
                .ctrl
                .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        }
    }
    unsafe fn add(&mut self) {
        if self.tabs.len() >= MAX_TABS {
            self.note = "Достигнут лимит вкладок QA".into();
            return;
        }
        let id = self.unique();
        self.tabs.push(Tab::new(id, String::new()));
        self.select(self.tabs.len() - 1);
        SetFocus(self.edit);
    }
    unsafe fn close(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        self.tabs[i].life.transition(State::Closing);
        self.tabs.remove(i);
        if self.tabs.is_empty() {
            self.add()
        } else {
            let n = if i < self.index {
                self.index - 1
            } else {
                self.index.min(self.tabs.len() - 1)
            };
            self.select(n)
        }
        self.dirty()
    }
    unsafe fn sleep(&mut self) {
        let i = self.index;
        let t = &mut self.tabs[i];
        t.life.protection.sound = t.view.as_ref().and_then(|v| v.audio().ok()).unwrap_or(true);
        if t.life.state != State::Active || t.life.protection.sound || t.life.protection.pinned {
            self.note = "Сон недоступен. Проверьте загрузку, звук и закрепление".into();
            return;
        }
        let warning="Вкладка перейдёт в фон. Таймеры, видео и работа страницы могут приостановиться. Сохраните изменения перед продолжением.";
        if MessageBoxW(
            self.h,
            wide(warning).as_ptr(),
            wide("Приостановить вкладку?").as_ptr(),
            MB_OKCANCEL | MB_DEFBUTTON2,
        ) != IDOK
        {
            return;
        }
        if self.tabs.len() == 1 {
            self.add()
        } else {
            self.select(if i == 0 { 1 } else { i - 1 })
        }
        let t = &self.tabs[i];
        let id = t.id;
        if let Some(ticket) = self.tabs[i].life.request_sleep() {
            if self.tabs[i]
                .view
                .as_ref()
                .unwrap()
                .sleep(self.hwnd(), id, ticket)
                .is_err()
            {
                emit(self.h, Event::Slept(id, ticket, false))
            }
        }
    }
    unsafe fn command(&mut self, c: usize) {
        let i = self.index;
        self.note.clear();
        match c {
            FIND | START => {
                SetFocus(self.edit);
                SendMessageW(self.edit, 0xb1, 0, -1);
            }
            FOCUS => {
                if let Some(v) = &self.current().view {
                    let _ = v
                        .ctrl
                        .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
            }
            ADD => self.add(),
            REMOVE => self.close(i),
            LEFT => self.select((i + self.tabs.len() - 1) % self.tabs.len()),
            RIGHT => self.select((i + 1) % self.tabs.len()),
            MODE => {
                self.office = !self.office;
                self.policy();
                self.dirty()
            }
            PIN => {
                let p = &mut self.tabs[i].life.protection;
                p.pinned = !p.pinned;
                self.policy()
            }
            STATS => {
                let mode = if self.office {
                    "Office Lite"
                } else {
                    "Balanced"
                };
                let free = metrics::available()
                    .map(|m| m.to_string())
                    .unwrap_or_else(|| "—".into());
                let live = self.tabs.iter().filter(|t| t.view.is_some()).count();
                let asleep = self
                    .tabs
                    .iter()
                    .filter(|t| t.life.state == State::Suspended)
                    .count();
                let message=format!(
                    "{}\n\nРежим     {mode}\nКонтроллеры     {live}     •     Сон     {asleep}\nСвободно ОЗУ     {free} МиБ\n\nАвтовыгрузка отключена для защиты данных.\nOffice Lite уменьшает цель памяти фоновых страниц.\nGPU и точная память вкладки недоступны.",
                    metrics::snapshot()
                );
                MessageBoxW(
                    self.h,
                    wide(&message).as_ptr(),
                    wide("NEXORA   /   Ресурсы").as_ptr(),
                    MB_OK,
                );
            }
            SLEEP => self.sleep(),
            GO | SUBMIT => {
                if let Some(url) = address(&text(self.edit)) {
                    SetFocus(self.h);
                    if let Some(v) = &self.tabs[i].view {
                        // Keep showing the committed source until SourceChanged.
                        if v.web.Navigate(&HSTRING::from(url)).is_err() {
                            self.note = "Не удалось открыть адрес".into();
                        }
                    } else {
                        self.tabs[i].url = url;
                        self.tabs[i].title.clear();
                        self.navigate(i);
                    }
                } else {
                    self.note = "Недопустимый адрес. Разрешены HTTP и HTTPS".into()
                }
            }
            RELOAD | BACK | NEXT | STOP | REFRESH => {
                if let Some(v) = &self.current().view {
                    let r = match c {
                        BACK => v.web.GoBack(),
                        NEXT => v.web.GoForward(),
                        STOP => v.web.Stop(),
                        RELOAD if self.current().life.state == State::Loading => v.web.Stop(),
                        _ => v.web.Reload(),
                    };
                    if r.is_err() {
                        self.note = "Действие недоступно".into()
                    }
                } else if matches!(c, RELOAD | REFRESH) {
                    self.retry(i)
                }
            }
            CLOSE.. => self.close(self.offset() + c - CLOSE),
            TAB.. => self.select(self.offset() + c - TAB),
            _ => {}
        }
    }
    unsafe fn event(&mut self, e: Event) {
        match e {
            Event::Command(c) => self.command(c),
            Event::Tick(1) => {
                KillTimer(self.h, 1);
                self.save();
                return;
            }
            Event::Tick(2) => {
                if IsIconic(self.h) == 0 {
                    let low = self.pressure.low;
                    if let Some(m) = metrics::available() {
                        self.pressure.update(m, self.clock.elapsed().as_secs())
                    }
                    if low != self.pressure.low {
                        self.policy()
                    }
                }
                return;
            }
            Event::Environment(env) => {
                self.starting = false;
                self.env = env;
                for i in 0..self.tabs.len() {
                    if self.tabs[i].life.state == State::Restoring {
                        if self.env.is_some() {
                            self.retry(i)
                        } else {
                            self.tabs[i].life.transition(State::Failed);
                            self.note="WebView2 недоступен. Проверьте Evergreen Runtime и политики Windows".into()
                        }
                    }
                }
            }
            Event::Ready(id, c) => {
                if let Some(i) = self.locate(id) {
                    self.tabs[i].creating = false;
                    if let Some(v) =
                        c.and_then(|ctrl| match engine::attach(self.hwnd(), id, ctrl.clone()) {
                            Ok(v) => Some(v),
                            Err(_) => {
                                let _ = ctrl.Close();
                                None
                            }
                        })
                    {
                        self.tabs[i].view = Some(v);
                        self.policy();
                        self.navigate(i)
                    } else {
                        self.tabs[i].life.transition(State::Failed);
                        self.note = "Контроллер или защитные функции WebView2 недоступны".into()
                    }
                } else if let Some(c) = c {
                    let _ = c.Close();
                }
            }
            Event::Started(id, n) => {
                if let Some(i) = self.locate(id) {
                    self.tabs[i].nav = n;
                    self.tabs[i].life.transition(State::Loading);
                    if i == self.index {
                        self.note.clear()
                    }
                }
            }
            Event::Source(id, url) => {
                if let Some(i) = self.locate(id) {
                    self.tabs[i].url = url;
                    self.dirty()
                }
            }
            Event::Title(id, title) => {
                if let Some(i) = self.locate(id) {
                    self.tabs[i].title = title
                }
            }
            Event::Done(id, n, ok) => {
                if let Some(i) = self.locate(id) {
                    if self.tabs[i].nav == n {
                        self.tabs[i].life.transition(if !ok {
                            State::Failed
                        } else if i == self.index {
                            State::Active
                        } else {
                            State::Background
                        });
                        if i == self.index && !ok && self.note.is_empty() {
                            self.note = "Страница не загружена. Проверьте адрес и соединение".into()
                        }
                        if ok {
                            self.dirty()
                        }
                    }
                }
            }
            Event::Notice(id, n) => {
                if self.current().id == id {
                    self.note = n.into()
                }
            }
            Event::Crash(id, browser) => {
                if self.locate(id).is_none() {
                    return;
                }
                if browser {
                    self.env = None
                }
                for i in 0..self.tabs.len() {
                    if self.tabs[i].id == id
                        || browser && (self.tabs[i].view.is_some() || self.tabs[i].creating)
                    {
                        self.tabs[i].view = None;
                        self.tabs[i].creating = false;
                        self.tabs[i].life.transition(State::Failed);
                        self.tabs[i].id = self.unique();
                    }
                }
                self.note = "Сбой WebView2. Нажмите F5 для повторной загрузки".into()
            }
            Event::Slept(id, ticket, ok) => {
                if let Some(i) = self.locate(id) {
                    if !self.tabs[i].life.finish_sleep(ticket, ok) {
                        if let Some(v) = &self.tabs[i].view {
                            let _ = v.web.cast::<ICoreWebView2_3>().and_then(|v| v.Resume());
                        }
                        self.note = "Сон отменён или недоступен".into()
                    }
                }
            }
            Event::Layout => {
                self.policy();
                arrange(self);
                return;
            }
            _ => {}
        }
        render(self)
    }
}
use windows::core::Interface;
fn profile(qa: Option<&str>) -> Option<PathBuf> {
    if let Some(name) = qa {
        if !name.is_empty() && !name.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        return Some(std::env::temp_dir().join(format!(
            "NexoraQA-{}",
            if name.is_empty() {
                format!(
                    "{}-{}",
                    std::process::id(),
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .ok()?
                        .as_nanos()
                )
            } else {
                name.to_string()
            }
        )));
    }
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("NexoraBrowser")
            .join("Default"),
    )
}
fn acquire(p: &std::path::Path) -> Option<File> {
    fs::create_dir_all(p).ok()?;
    let f = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(p.join("instance.lock"))
        .ok()?;
    f.try_lock().ok()?;
    Some(f)
}
fn main() {
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return;
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        run();
        CoUninitialize();
    }
}
unsafe fn run() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let qa = args.iter().find_map(|s| {
        if s == "--qa" {
            Some("")
        } else {
            s.strip_prefix("--qa=")
        }
    });
    let Some(profile) = profile(qa) else { return };
    let Some(_lock) = acquire(&profile) else {
        MessageBoxW(
            null_mut(),
            wide("Профиль занят или недоступен").as_ptr(),
            wide("NEXORA").as_ptr(),
            MB_OK,
        );
        return;
    };
    let session = Session::read(&profile.join("session.json"));
    let class = wide("NexoraFoundation");
    let instance = GetModuleHandleW(null());
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(ui::proc),
        hInstance: instance,
        lpszClassName: class.as_ptr(),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..Default::default()
    });
    let h = CreateWindowExW(
        0,
        class.as_ptr(),
        wide(if qa.is_some() {
            "NEXORA    /    QA"
        } else {
            "NEXORA"
        })
        .as_ptr(),
        WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        1120,
        715,
        null_mut(),
        null_mut(),
        instance,
        null(),
    );
    if h.is_null() {
        return;
    }
    let dark = 1i32;
    DwmSetWindowAttribute(h, 20, (&dark as *const i32).cast(), 4);
    init(h);
    let mut f = edit_font(h, null_mut());
    let mut app = App {
        h,
        edit: GetDlgItem(h, ADDRESS as i32),
        tabs: vec![Tab::new(1, String::new())],
        index: 0,
        serial: 1,
        profile: profile.clone(),
        env: None,
        starting: false,
        office: session.office,
        pressure: Pressure::default(),
        clock: Instant::now(),
        note: String::new(),
    };
    for url in session.urls {
        let id = app.unique();
        app.tabs.push(Tab::new(id, url))
    }
    ShowWindow(h, SW_SHOW);
    SetFocus(app.edit);
    render(&app);
    SetTimer(h, 2, 15000, None);
    let mut msg = MSG::default();
    'outer: while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        let key = msg.wParam as u32;
        let command = if matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN)
            && (msg.hwnd == h || GetParent(msg.hwnd) == h && GetDlgCtrlID(msg.hwnd) > 0)
        {
            if key == 13 && msg.hwnd == app.edit {
                Some(SUBMIT)
            } else if key == 9
                && msg.hwnd == app.edit
                && GetKeyState(17) >= 0
                && app.current().view.is_some()
            {
                Some(FOCUS)
            } else {
                shortcut(
                    key,
                    GetKeyState(17) < 0,
                    GetKeyState(18) < 0,
                    GetKeyState(16) < 0,
                )
            }
        } else {
            None
        };
        if let Some(cmd) = command {
            emit(h, Event::Command(cmd))
        } else if !(msg.message == WM_KEYDOWN && key == 9 && IsDialogMessageW(h, &msg) != 0) {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        while let Some(e) = QUEUE.with_borrow_mut(|q| q.pop_front()) {
            match e {
                Event::Quit => {
                    app.save();
                    app.tabs.clear();
                    app.env = None;
                    DestroyWindow(h);
                    break 'outer;
                }
                Event::Dpi => {
                    f = edit_font(h, f);
                    arrange(&app)
                }
                _ => app.event(e),
            }
        }
    }
    DeleteObject(f);
    drop(app);
    drop(_lock);
    if qa == Some("") {
        // The Evergreen browser may release profile files after Close returns.
        for _ in 0..15 {
            if fs::remove_dir_all(&profile).is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_isolation() {
        assert_ne!(profile(Some("")), profile(None));
        assert_eq!(profile(Some("../Default")), None);
        let p = profile(Some("")).unwrap();
        let lock = acquire(&p).unwrap();
        assert!(acquire(&p).is_none());
        drop(lock);
        assert!(acquire(&p).is_some());
        fs::remove_dir_all(p).unwrap()
    }
    #[test]
    fn keyboard() {
        assert_eq!(shortcut(84, true, false, false), Some(ADD));
        assert_eq!(shortcut(84, false, false, false), None);
        assert_eq!(shortcut(9, true, false, true), Some(LEFT))
    }
}
