#![windows_subsystem = "windows"]
mod engine;
mod metrics;
mod ui;
use browser_core::{
    address_with, location, safe_entry, Lifecycle, Pressure, Session, State, Writer, MAX_TABS,
};
use engine::{Controller, Environment, View};
use std::{
    cell::RefCell,
    collections::VecDeque,
    fs::{self, File},
    path::PathBuf,
    ptr::{null, null_mut},
    time::Instant,
};
use std::{path::Path, sync::Arc, time::Duration};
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Key {
    tab: u64,
    env: u64,
    view: u64,
}
enum Event {
    Layout,
    Dpi,
    Focus,
    Quit,
    Tick(usize),
    Command(usize),
    SaveError,
    Sound(Key, bool),
    Environment(u64, Option<Environment>),
    Accelerator(Key, usize),
    Ready(Key, Option<Controller>),
    Started(Key, u64),
    Done(Key, u64, bool),
    Source(Key, u64, String),
    Title(Key, u64, String),
    Notice(Key, &'static str),
    Slept(Key, u64, bool),
    Crash(Key, bool),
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
            84 if shift => Some(REOPEN),
            84 => Some(ADD),
            72 => Some(HISTORY),
            66 => Some(BOOKMARKS),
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
    view_epoch: u64,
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
            view_epoch: 0,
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
    epoch: u64,
    writer: Option<Writer>,
    prefs: Session,
    guest: bool,
    recent: Vec<String>,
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
    fn key(&self, i: usize) -> Key {
        Key {
            tab: self.tabs[i].id,
            env: self.epoch,
            view: self.tabs[i].view_epoch,
        }
    }
    fn matched(&self, k: Key) -> Option<usize> {
        self.locate(k.tab).filter(|i| self.key(*i) == k)
    }
    fn save(&mut self) {
        if let Some(writer) = &mut self.writer {
            let mut s = self.prefs.clone();
            s.office = self.office;
            s.active = self.index;
            s.urls = self.tabs.iter().map(|t| t.url.clone()).collect();
            s.pinned = self.tabs.iter().map(|t| t.life.protection.pinned).collect();
            writer.submit(s);
            if writer.error() {
                self.note = "Не удалось сохранить сессию; предыдущая копия сохранена".into()
            }
        }
    }
    unsafe fn policy(&mut self) {
        let minimized = IsIconic(self.h) != 0;
        for (i, t) in self.tabs.iter().enumerate() {
            if let Some(v) = &t.view {
                let low = (self.office || self.pressure.low)
                    && !t.life.protection.pinned
                    && !t.life.pending
                    && t.life.state == State::Background
                    && v.audio().ok() == Some(false)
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
            self.tabs[i].view_epoch += 1;
            if engine::create(self.hwnd(), env, self.key(i)).is_err() {
                emit(self.h, Event::Ready(self.key(i), None))
            }
        } else if !self.starting {
            self.starting = true;
            self.epoch += 1;
            if engine::start(
                self.hwnd(),
                &self.profile.join("web").to_string_lossy(),
                self.epoch,
            )
            .is_err()
            {
                emit(self.h, Event::Environment(self.epoch, None))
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
        self.dirty();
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
        if let Some(u) = location(&self.tabs[i].url) {
            self.recent.retain(|v| v != &u);
            self.recent.push(u);
            if self.recent.len() > 12 {
                self.recent.remove(0);
            }
        }
        self.tabs.remove(i);
        if self.starting && !self.tabs.iter().any(|t| t.life.state == State::Restoring) {
            self.epoch += 1;
            self.starting = false;
        }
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
        let key = self.key(i);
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
        // A modal Win32 loop can deliver COM callbacks. Do not authorize a queued state change.
        let unsettled = QUEUE.with_borrow(|q| {
            q.iter().any(|v| {
                !matches!(
                    v,
                    Event::Layout | Event::Dpi | Event::Focus | Event::Tick(_)
                )
            })
        });
        if unsettled
            || self.matched(key) != Some(self.index)
            || self.tabs[i].life.state != State::Active
            || self.tabs[i].life.protection.pinned
            || self.tabs[i].view.as_ref().and_then(|v| v.audio().ok()) != Some(false)
        {
            self.note = "Состояние вкладки изменилось; сон отменён".into();
            return;
        }
        if self.tabs.len() == 1 {
            self.add()
        } else {
            self.select(if i == 0 { 1 } else { i - 1 })
        }
        if self.index == i || self.matched(key) != Some(i) {
            return;
        }
        self.tabs[i].life.protection.sound =
            self.tabs[i].view.as_ref().and_then(|v| v.audio().ok()) != Some(false);
        if let Some(ticket) = self.tabs[i].life.request_sleep() {
            if !self.tabs[i]
                .view
                .as_ref()
                .is_some_and(|v| v.sleep(self.hwnd(), key, ticket).is_ok())
            {
                emit(self.h, Event::Slept(key, ticket, false))
            }
        }
    }
    unsafe fn reopen_url(&mut self, url: String) {
        if self.tabs.len() >= MAX_TABS {
            self.note = "Достигнут лимит вкладок".into();
            return;
        }
        self.add();
        let i = self.index;
        self.tabs[i].url = url;
        self.navigate(i);
        self.dirty()
    }
    unsafe fn choose(&self, items: &[String]) -> Option<usize> {
        let m = CreatePopupMenu();
        if m.is_null() {
            return None;
        }
        for (i, u) in items.iter().enumerate() {
            let safe = u.replace('&', "&&");
            AppendMenuW(m, MF_STRING, i + 1, wide(&safe).as_ptr());
        }
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY, p.x, p.y, 0, self.h, null());
        DestroyMenu(m);
        (id > 0).then(|| id as usize - 1)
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
            MENU => {
                let opts = [
                    "Все вкладки…",
                    "Вернуть закрытую вкладку",
                    "Добавить текущую в закладки",
                    "Открыть закладки…",
                    "Открыть историю…",
                    "Очистить историю оболочки",
                    "Сменить поисковик…",
                    "Открыть профиль…",
                    "Светлая / тёмная тема",
                    "Очистить закладки оболочки",
                ]
                .map(String::from);
                if let Some(id) = self.choose(&opts) {
                    if let Some(cmd) = [
                        ALL_TABS,
                        REOPEN,
                        MARK,
                        BOOKMARKS,
                        HISTORY,
                        CLEAR,
                        ENGINE,
                        PROFILE,
                        THEME,
                        CLEAR_MARKS,
                    ]
                    .get(id)
                    {
                        self.command(*cmd)
                    }
                }
            }
            REOPEN => {
                if let Some(u) = self.recent.pop() {
                    self.reopen_url(u)
                }
            }
            ALL_TABS => {
                let labels = self
                    .tabs
                    .iter()
                    .enumerate()
                    .map(|(i, t)| {
                        format!(
                            "{}  {}",
                            i + 1,
                            if t.title.is_empty() {
                                if t.url.is_empty() {
                                    "Новая вкладка"
                                } else {
                                    &t.url
                                }
                            } else {
                                &t.title
                            }
                        )
                    })
                    .collect::<Vec<_>>();
                if let Some(i) = self.choose(&labels) {
                    self.select(i)
                }
            }
            MARK => {
                if !self.guest {
                    if let Some(u) = location(&self.current().url) {
                        push_url(&mut self.prefs.bookmarks, u);
                        self.dirty()
                    }
                } else {
                    self.note = "Гость: закладки не сохраняются".into()
                }
            }
            HISTORY | BOOKMARKS => {
                let src = if c == HISTORY {
                    &self.prefs.history
                } else {
                    &self.prefs.bookmarks
                };
                let filter = if GetFocus() == self.edit {
                    let v = text(self.edit);
                    if v != self.current().url {
                        v.to_lowercase()
                    } else {
                        String::new()
                    }
                } else {
                    String::new()
                };
                let options = src
                    .iter()
                    .rev()
                    .filter(|u| u.to_lowercase().contains(&filter))
                    .cloned()
                    .collect::<Vec<_>>();
                if options.is_empty() {
                    self.note = "Список пуст или совпадений нет".into()
                } else if let Some(i) = self.choose(&options) {
                    if let Some(u) = options.get(i) {
                        self.reopen_url(u.clone())
                    }
                }
            }
            CLEAR | CLEAR_MARKS => {
                if MessageBoxW(
                    self.h,
                    wide("Очистить выбранный список оболочки? Данные сайтов не изменятся.")
                        .as_ptr(),
                    wide("NEXORA").as_ptr(),
                    MB_OKCANCEL | MB_DEFBUTTON2,
                ) == IDOK
                {
                    if c == CLEAR {
                        self.prefs.history.clear()
                    } else {
                        self.prefs.bookmarks.clear()
                    }
                    self.save()
                }
            }
            ENGINE => {
                if let Some(v) = self.choose(&["Google", "DuckDuckGo", "Bing"].map(String::from)) {
                    self.prefs.search = v as u8;
                    self.dirty()
                }
            }
            THEME => {
                self.prefs.light = !self.prefs.light;
                ui::set_light(self.prefs.light);
                let dark = i32::from(!self.prefs.light);
                DwmSetWindowAttribute(self.h, 20, (&dark as *const i32).cast(), 4);
                self.dirty();
            }
            PROFILE => {
                if let Some(v) = self.choose(
                    &["Основной", "Рабочий", "Личный", "Гостевой (временный)"].map(String::from),
                ) {
                    if let Some(arg) = [
                        "--profile=Default",
                        "--profile=Work",
                        "--profile=Personal",
                        "--qa",
                    ]
                    .get(v)
                    {
                        if std::env::current_exe()
                            .and_then(|p| std::process::Command::new(p).arg(arg).spawn())
                            .is_err()
                        {
                            self.note = "Не удалось открыть профиль".into()
                        }
                    }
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
                self.dirty();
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
                let runtime_count = self
                    .env
                    .as_ref()
                    .and_then(|e| engine::process_count(e).ok())
                    .map_or_else(|| "недоступно".into(), |n| n.to_string());
                let live = self.tabs.iter().filter(|t| t.view.is_some()).count();
                let asleep = self
                    .tabs
                    .iter()
                    .filter(|t| t.life.state == State::Suspended)
                    .count();
                let cur = self.current();
                let audio = cur.view.as_ref().and_then(|v| v.audio().ok()).map_or(
                    "неизвестно",
                    |b| if b { "активен" } else { "нет" },
                );
                let hint = cur
                    .view
                    .as_ref()
                    .map(|v| v.hint_status())
                    .unwrap_or_else(|| "Нет контроллера".into());
                let inspect=format!("Вкладка: {:?}; закреплена: {}; звук: {}; запрос сна: {}.\nСостояние редакторов и звонков неизвестно: автовыгрузка запрещена.",cur.life.state,cur.life.protection.pinned,audio,cur.life.pending);
                let message=format!(
                    "{}\n\nРежим     {mode}\nКонтроллеры     {live}     •     Сон     {asleep}\nСвободно ОЗУ     {free} МиБ\n\nАвтовыгрузка отключена для защиты данных.\nOffice Lite уменьшает цель памяти фоновых страниц.\nGPU и точная память вкладки недоступны.\n{inspect}\n{hint}\nWebView2 сообщает о {runtime_count} процессах профиля (без Crashpad).",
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
                if let Some(url) = address_with(&text(self.edit), self.prefs.search) {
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
            Event::Sound(k, playing) => {
                if let Some(i) = self.matched(k) {
                    let t = &mut self.tabs[i];
                    t.life.protection.sound = playing;
                    if playing && (t.life.pending || t.life.state == State::Suspended) {
                        let resumed = t.view.as_ref().is_some_and(|v| {
                            v.web
                                .cast::<ICoreWebView2_3>()
                                .and_then(|w| w.Resume())
                                .is_ok()
                        });
                        t.life.transition(if !resumed {
                            State::Failed
                        } else if i == self.index {
                            State::Active
                        } else {
                            State::Background
                        });
                    }
                    self.policy();
                }
            }
            Event::SaveError => {
                self.note = "Не удалось сохранить сессию. Проверьте доступ к диску".into()
            }
            Event::Accelerator(k, c) => {
                if self.matched(k) == Some(self.index) {
                    self.command(c)
                }
            }
            Event::Tick(1) => {
                KillTimer(self.h, 1);
                self.save();
                return;
            }
            Event::Tick(2) => {
                {
                    if self.writer.as_ref().is_some_and(Writer::error) {
                        self.note = "Не удалось сохранить сессию; проверьте доступ к диску".into();
                        render(self)
                    }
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
            Event::Environment(epoch, env) => {
                if epoch != self.epoch || !self.starting {
                    return;
                }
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
                if let Some(i) = self.matched(id) {
                    if !self.tabs[i].creating {
                        if let Some(c) = c {
                            let _ = c.Close();
                        }
                        return;
                    }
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
                if let Some(i) = self.matched(id) {
                    if n < self.tabs[i].nav {
                        return;
                    }
                    self.tabs[i].nav = n;
                    self.tabs[i].life.transition(State::Loading);
                    if i == self.index {
                        self.note.clear()
                    }
                }
            }
            Event::Source(id, n, url) => {
                if let Some(i) = self.matched(id).filter(|i| self.tabs[*i].nav == n) {
                    self.tabs[i].url = url;
                    self.dirty()
                }
            }
            Event::Title(id, n, title) => {
                if let Some(i) = self.matched(id).filter(|i| self.tabs[*i].nav == n) {
                    self.tabs[i].title = title
                }
            }
            Event::Done(id, n, ok) => {
                if let Some(i) = self.matched(id) {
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
                            if !self.guest {
                                if let Some(u) = location(&self.tabs[i].url) {
                                    push_url(&mut self.prefs.history, u)
                                }
                            }
                            self.dirty()
                        }
                    }
                }
            }
            Event::Notice(id, n) => {
                if self.matched(id) == Some(self.index) {
                    self.note = n.into()
                }
            }
            Event::Crash(id, browser) => {
                if id.env != self.epoch || (!browser && self.matched(id).is_none()) {
                    return;
                }
                if browser {
                    self.env = None;
                    self.epoch += 1;
                    self.starting = false;
                }
                for i in 0..self.tabs.len() {
                    if self.tabs[i].id == id.tab
                        || browser && (self.tabs[i].view.is_some() || self.tabs[i].creating)
                    {
                        self.tabs[i].view = None;
                        self.tabs[i].creating = false;
                        self.tabs[i].life.transition(State::Failed);
                        self.tabs[i].view_epoch += 1;
                        self.tabs[i].nav = 0;
                    }
                }
                self.note = "Сбой WebView2. Нажмите F5 для повторной загрузки".into()
            }
            Event::Slept(id, ticket, ok) => {
                if let Some(i) = self.matched(id) {
                    let was_current =
                        self.tabs[i].life.pending && self.tabs[i].life.generation == ticket;
                    if !self.tabs[i].life.finish_sleep(ticket, ok) {
                        if (ok || was_current)
                            && self.tabs[i].life.state != State::Suspended
                            && !self.tabs[i].life.pending
                        {
                            if let Some(v) = &self.tabs[i].view {
                                let _ = v.web.cast::<ICoreWebView2_3>().and_then(|v| v.Resume());
                            }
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
fn push_url(list: &mut Vec<String>, value: String) {
    list.retain(|s| s != &value);
    list.push(value);
    if list.len() > 100 {
        list.remove(0);
    }
}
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
    for parent in p.ancestors() {
        match safe_entry(parent) {
            Ok(()) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(_) => return None,
        }
    }
    fs::create_dir_all(p).ok()?;
    match safe_entry(&p.join("instance.lock")) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(_) => return None,
    }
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
    let invalid = || {
        MessageBoxW(
            null_mut(),
            wide("Недопустимый или недоступный профиль; запуск отменён").as_ptr(),
            wide("NEXORA").as_ptr(),
            MB_OK,
        );
    };
    if args
        .iter()
        .any(|a| a != "--qa" && !a.starts_with("--qa=") && !a.starts_with("--profile="))
        || args.len() > 1
    {
        invalid();
        return;
    }
    let named = args.iter().find_map(|s| s.strip_prefix("--profile="));
    if named.is_some_and(|n| !matches!(n, "Default" | "Personal" | "Work"))
        || (qa.is_some() && named.is_some())
    {
        invalid();
        return;
    }
    let Some(mut profile) = profile(qa) else {
        invalid();
        return;
    };
    if let Some(n) = named {
        profile.set_file_name(n);
    }
    if qa == Some("") && fs::create_dir(&profile).is_err() {
        invalid();
        return;
    }
    let Some(_lock) = acquire(&profile) else {
        MessageBoxW(
            null_mut(),
            wide("Профиль занят или недоступен").as_ptr(),
            wide("NEXORA").as_ptr(),
            MB_OK,
        );
        return;
    };
    let lock = Arc::new(_lock);
    let path = profile.join("session.json");
    let (mut session, load_note, can_write) = match Session::load(&path) {
        Ok((s, backup)) => (
            s,
            if backup {
                "Восстановлена резервная копия сессии"
            } else {
                ""
            },
            true,
        ),
        Err(_) => (
            Session::default(),
            "Снимок недоступен. Запись отключена для защиты данных",
            false,
        ),
    };
    if qa.is_some() {
        session.history.clear();
        session.bookmarks.clear();
    }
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
    let writer = if can_write {
        {
            let thread_hwnd = h as usize;
            Writer::start(path, lock.clone(), move || {
                PostMessageW(thread_hwnd as HWND, WM_APP + 2, 0, 0);
            })
            .ok()
        }
    } else {
        None
    };
    let load_note = if can_write && writer.is_none() {
        "Запись сессии недоступна"
    } else {
        load_note
    };
    ui::set_light(session.light);
    let dark = i32::from(!session.light);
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
        epoch: 0,
        writer,
        prefs: session.clone(),
        guest: qa.is_some(),
        recent: Vec::new(),
        office: session.office,
        pressure: Pressure::default(),
        clock: Instant::now(),
        note: load_note.into(),
    };
    if !session.urls.is_empty() {
        app.tabs.clear();
        for (i, url) in session.urls.into_iter().enumerate() {
            let id = app.unique();
            let mut t = Tab::new(id, url);
            t.life.protection.pinned = session.pinned.get(i).copied().unwrap_or(false);
            app.tabs.push(t)
        }
        app.index = session.active.min(app.tabs.len() - 1);
        label(app.edit, &app.current().url);
    }

    ShowWindow(h, SW_SHOW);
    SetFocus(app.edit);
    render(&app);
    SetTimer(h, 2, 15000, None);
    let mut cleanup_permitted = false;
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
                    cleanup_permitted = true;
                    if let Some(w) = app.writer.take() {
                        if w.finish(Duration::from_secs(3)).is_err() {
                            cleanup_permitted = false;
                            MessageBoxW(h,wide("Последние изменения не подтверждены на диске. Предыдущий снимок сохранён, если он существовал.").as_ptr(),wide("NEXORA • Сохранение").as_ptr(),MB_OK);
                        }
                    }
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
    if qa == Some("") {
        // Only this fresh, exclusive guest directory. Never delete persistent profiles.
        let lockfile = profile.join("instance.lock");
        let done = cleanup_permitted && cleanup_guest(&profile, &lockfile);
        drop(lock);
        let removed = done && fs::remove_file(lockfile).is_ok() && fs::remove_dir(&profile).is_ok();
        if !removed {
            MessageBoxW(null_mut(),wide(&format!("Временный профиль занят и не удалён. После закрытия Runtime можно удалить только этот каталог:\n{}",profile.display())).as_ptr(),wide("NEXORA • Гостевой профиль").as_ptr(),MB_OK);
        }
    }
}
fn cleanup_guest(profile: &Path, lock: &Path) -> bool {
    for _ in 0..15 {
        if safe_entry(profile).is_err() {
            return false;
        }
        let Ok(entries) = fs::read_dir(profile) else {
            return false;
        };
        let mut ok = true;
        for entry in entries {
            let Ok(e) = entry else { return false };
            let p = e.path();
            if p == lock {
                continue;
            }
            // Reject reparse targets, including unexpected junctions: leave evidence, never follow.
            if safe_entry(&p).is_err() {
                return false;
            }
            ok &= if e.file_type().is_ok_and(|t| t.is_dir()) {
                fs::remove_dir_all(&p).is_ok()
            } else {
                fs::remove_file(&p).is_ok()
            };
        }
        if ok {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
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
    fn old_controller_or_environment_cannot_match_new() {
        let current = Key {
            tab: 8,
            view: 3,
            env: 4,
        };
        assert_ne!(current, Key { view: 2, ..current });
        assert_ne!(current, Key { env: 3, ..current });
        assert_ne!(current, Key { tab: 7, ..current });
    }
    #[test]
    fn keyboard() {
        assert_eq!(shortcut(84, true, false, false), Some(ADD));
        assert_eq!(shortcut(84, false, false, false), None);
        assert_eq!(shortcut(9, true, false, true), Some(LEFT))
    }
}
