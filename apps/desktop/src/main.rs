#![windows_subsystem = "windows"]
mod appearance_handoff;
mod design;
mod panels;
use panels::*;
mod engine;
mod metrics;
mod privacy;
mod shield_runtime;
#[cfg(test)]
mod test_gate;
mod ui;
use browser_core::watchdog::{Flight, Phase, CREATE_MS};
use browser_core::{
    address_with, location, safe_entry, Lifecycle, Pressure, Session, State, Writer, MAX_TABS,
};
use browser_core::{
    resource::{Budget, Candidate, Mode},
    TabDescriptor, WriteStatus,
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
use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC;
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
    BoundTab(u64, bool),
    SaveError,
    ExportResult(bool),
    InspectorReady(u32),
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
    #[cfg(test)]
    let e = match test_gate::filter(e) {
        Some(e) => e,
        None => return,
    };
    QUEUE.with_borrow_mut(|q| q.push_back(e));
    unsafe {
        PostMessageW(h, WM_APP + 1, 0, 0);
    }
}
fn shortcut(k: u32, ctrl: bool, alt: bool, shift: bool) -> Option<usize> {
    if ctrl {
        return match k {
            48 | 96 => Some(shield_runtime::ZOOM_RESET),
            107 | 187 => Some(shield_runtime::ZOOM_IN),
            109 | 189 => Some(shield_runtime::ZOOM_OUT),
            49..=57 => Some(SHORTCUT_TAB + (k - 49) as usize),
            70 => Some(FIND_DOCUMENT),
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
    reader: bool,
    flight: Option<Flight>,
    create_until: u64,
    idle_since: u64,
    restoring_since: Option<Instant>,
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
            reader: false,
            flight: None,
            create_until: 0,
            idle_since: 0,
            restoring_since: None,
        }
    }
}
struct App {
    zoom_by_site: std::collections::BTreeMap<String, f64>,
    shield: std::rc::Rc<shield_runtime::Profile>,
    h: HWND,
    native: Native,
    edit: HWND,
    tabs: Vec<Tab>,
    index: usize,
    serial: u64,
    office: bool,
    pressure: Pressure,
    budget: Budget,
    custom: bool,
    custom_warm: usize,
    slow_restore: bool,
    reclaims: u64,
    clear_waiting: bool,
    inspecting: bool,
    env: Option<Environment>,
    epoch: u64,
    writer: Option<Writer>,
    prefs: Session,
    guest: bool,
    recent: Vec<String>,
    session_marks: Vec<String>,
    lab_cards: bool,
    starting: bool,
    start_until: u64,
    profile: PathBuf,
    note: String,
    clock: Instant,
}
impl App {
    fn now_ms(&self) -> u64 {
        self.clock.elapsed().as_millis() as u64
    }
    fn current(&self) -> &Tab {
        &self.tabs[self.index]
    }
    fn offset(&self) -> usize {
        let g = unsafe { ui::geometry(self) };
        let n = design::anchored(
            self.native.first.get(),
            self.index,
            self.tabs.len(),
            g.count,
            self.native.follow.get(),
        );
        self.native.first.set(n);
        n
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
            s.custom = self.custom;
            s.warm = self.custom_warm as u8;
            s.tabs = self
                .tabs
                .iter()
                .map(|t| TabDescriptor::from_live(t.reader, &t.url))
                .collect();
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
                let visible = i == self.index
                    && self.native.page == Page::Document
                    && !minimized
                    && !t.flight.is_some_and(|op| op.blocks_display())
                    && t.life.state != State::Suspended
                    && t.life.state != State::Failed;
                if v.visibility(visible).is_err() {
                    self.note = "Не удалось изменить видимость страницы".into();
                }
                if v.hint(!visible && low).is_err() {
                    self.note = "Подсказка памяти недоступна".into();
                }
            }
        }
    }
    unsafe fn retry(&mut self, i: usize) {
        if self.tabs[i].creating || (self.tabs[i].url.is_empty() && !self.tabs[i].reader) {
            return;
        }
        self.tabs[i].life.transition(State::Restoring);
        if let Some(env) = &self.env {
            self.tabs[i].creating = true;
            self.tabs[i].create_until = self.now_ms().saturating_add(CREATE_MS);
            self.tabs[i].view_epoch += 1;
            if engine::create(self.hwnd(), env, self.key(i)).is_err() {
                emit(self.h, Event::Ready(self.key(i), None))
            }
        } else if !self.starting {
            self.starting = true;
            self.start_until = self.now_ms().saturating_add(CREATE_MS);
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
            let result = v.web.Navigate(&HSTRING::from(if t.reader {
                engine::reader_uri(self.lab_cards)
            } else {
                &t.url
            }));
            if result.is_err() {
                t.life.transition(State::Failed);
                self.note = "Не удалось открыть адрес".into();
            }
        } else {
            self.retry(i)
        }
    }
    unsafe fn apply_site_zoom(&self, i: usize) {
        if let Some(v) = self.tabs.get(i).and_then(|t| t.view.as_ref()) {
            let origin = v.document.origin.borrow();
            if let Some(z) = origin.as_deref().and_then(|o| self.zoom_by_site.get(o)) {
                if v.ctrl.SetZoomFactor(*z).is_ok() {
                    v.adjusted_zoom.set(true);
                }
            } else if v.adjusted_zoom.replace(false) && v.ctrl.SetZoomFactor(1.0).is_err() {
                v.adjusted_zoom.set(true);
            }
        }
    }
    unsafe fn select(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        if self.native.page != Page::Document {
            self.exit_page(false);
        }
        self.native.follow.set(true);
        self.note.clear();
        if let Some(old) = self.tabs.get_mut(self.index) {
            if self.index != i {
                old.idle_since = self.clock.elapsed().as_secs();
            }
            if old.life.state == State::Active {
                old.life.transition(State::Background)
            }
        }
        self.index = i;
        self.apply_site_zoom(i);
        self.dirty();
        let t = &mut self.tabs[i];
        if let Some(op) = t.flight.as_mut() {
            op.wake = true;
            self.note = match op.phase {
                Phase::Waiting => "Ожидание сна: Esc отменить ожидание, F5 проверить вкладку.",
                Phase::Unproven => "Сон не подтверждён: F5 проверить состояние; вкладка сохранена.",
                Phase::GuardedAwake => {
                    "Вкладка активна; повторный сон заблокирован до ответа WebView2."
                }
            }
            .into();
        }
        if t.life.state == State::Suspended && t.flight.is_none() {
            if t.view.as_ref().is_some_and(|v| v.resume().is_ok()) {
                t.life.transition(State::Active);
            } else {
                t.life.transition(State::Failed);
                t.flight = Some(Flight::settled_failure(t.life.generation, t.nav));
                self.note = "Пробуждение не подтверждено. F5: проверить без перезагрузки".into();
            }
        } else if t.life.state == State::Background
            && !t.life.pending
            && !t.flight.is_some_and(|op| op.blocks_display())
        {
            t.life.transition(State::Active);
        }
        // Foreground is made visible only after verified awake state or exact completion.

        SetFocus(self.h);
        label(self.edit, &t.url);
        if t.life.state == State::Discarded {
            t.restoring_since = Some(Instant::now());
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
        if !self.starting
            && !self
                .tabs
                .iter()
                .any(|t| t.creating || t.view.is_some() || t.life.state == State::Restoring)
            && self.env.take().is_some()
        {
            self.epoch += 1;
        }
        self.dirty()
    }
    unsafe fn sleep(&mut self) {
        let i = self.index;
        let t = &mut self.tabs[i];
        t.life.protection.sound = t.view.as_ref().and_then(|v| v.audio().ok()).unwrap_or(true);
        if t.flight.is_some()
            || t.life.state != State::Active
            || t.life.protection.sound
            || t.life.protection.pinned
        {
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
        if self.tabs[i].flight.is_some()
            || !self.tabs[i]
                .view
                .as_ref()
                .is_some_and(|v| v.actually_hidden())
        {
            return;
        }
        if let Some(ticket) = self.tabs[i].life.request_sleep() {
            self.tabs[i].flight = Some(Flight::new(ticket, self.tabs[i].nav, self.now_ms()));
            if !self.tabs[i]
                .view
                .as_ref()
                .is_some_and(|v| v.sleep(self.hwnd(), key, ticket).is_ok())
            {
                emit(self.h, Event::Slept(key, ticket, false))
            }
        }
    }
    fn unsettled() -> bool {
        QUEUE.with_borrow(|q| {
            q.iter().any(|e| {
                !matches!(
                    e,
                    Event::Layout | Event::Dpi | Event::Focus | Event::Tick(_)
                )
            })
        })
    }
    unsafe fn candidate(&self, i: usize) -> Candidate {
        let t = &self.tabs[i];
        Candidate {
            id: t.id,
            safe: t.reader,
            background: i != self.index && t.life.state == State::Background,
            hidden: t.view.as_ref().is_some_and(|v| v.actually_hidden()),
            pinned: t.life.protection.pinned,
            silent: t.view.as_ref().and_then(|v| v.audio().ok()).map(|b| !b),
            pending: t.creating || t.flight.is_some() || t.life.pending,
            idle_since: t.idle_since,
        }
    }
    fn mode(&self) -> Mode {
        if !self.office {
            Mode::Balanced
        } else if self.custom {
            Mode::Custom
        } else {
            Mode::Office
        }
    }
    fn warm_limit(&self, total: u64) -> usize {
        if self.custom && !self.budget.constrained {
            self.custom_warm
        } else {
            self.budget
                .warm_limit(self.mode(), total, self.slow_restore)
        }
    }
    /// Reconcile the existing controller. Timeout/Cancel is not permission to reload.
    unsafe fn reconcile_suspend(&mut self, i: usize) -> bool {
        if self.tabs[i].flight.is_none() {
            return false;
        }
        let awake = self.tabs[i]
            .view
            .as_ref()
            .is_some_and(|v| v.suspended() == Ok(false) || v.resume().is_ok());
        let t = &mut self.tabs[i];
        let op = t.flight.as_mut().expect("checked outstanding ticket");
        let prior = op.phase;
        op.recovery(awake);
        if !awake {
            t.life.transition(State::Failed);
        } else if matches!(
            t.life.state,
            State::Suspended | State::Background | State::Active
        ) || (t.life.state == State::Failed && prior == Phase::Unproven)
        {
            t.life.transition(if i == self.index {
                State::Active
            } else {
                State::Background
            });
        }
        let finished = awake && op.completed;
        if finished {
            t.flight = None;
        }
        if i == self.index {
            self.note=if finished{"Вкладка разбужена без перезагрузки."}else if awake{"Вкладка разбужена без перезагрузки. Новый сон заблокирован до ответа WebView2."}
            else {"Состояние вкладки неизвестно. F5: проверить снова; Esc: повторить без перезагрузки."}.into();
        }
        self.policy();
        awake
    }
    unsafe fn watchdog(&mut self) {
        let now = self.now_ms();
        let mut changed = false;
        if self.starting && now >= self.start_until {
            self.starting = false;
            self.epoch += 1;
            for t in &mut self.tabs {
                if t.life.state == State::Restoring && t.view.is_none() {
                    t.life.transition(State::Failed);
                }
            }
            self.note = "WebView2 не ответил при запуске среды. F5: повторить.".into();
            changed = true;
        }
        for i in 0..self.tabs.len() {
            let t = &mut self.tabs[i];
            if t.creating && now >= t.create_until {
                t.creating = false;
                t.view_epoch += 1;
                t.life.transition(State::Failed);
                if i == self.index {
                    self.note = "WebView2 не ответил при создании вкладки. F5: повторить.".into();
                }
                changed = true;
            }
            if let Some(op) = self.tabs[i].flight {
                let drift = op.phase == Phase::GuardedAwake
                    && self.tabs[i].view.as_ref().and_then(|v| v.suspended().ok()) != Some(false);
                if op.expired(now) || drift {
                    self.reconcile_suspend(i);
                    changed = true;
                }
            }
        }
        if changed {
            render(self);
        }
    }
    /// Last resort after a failed SDK reconciliation. No POST, query or fragment replay.
    unsafe fn offer_recreate(&mut self, i: usize) {
        let k = self.key(i);
        let nav = self.tabs[i].nav;
        let Some(ticket) = self.tabs[i].flight.map(|o| o.ticket) else {
            return;
        };
        if !self.tabs[i].reader && location(&self.tabs[i].url).is_none() {
            self.note = "Нет безопасного адреса для повторной загрузки. Вкладка сохранена.".into();
            return;
        }
        if MessageBoxW(self.h,wide("WebView2 не подтвердил пробуждение. Закрыть только эту вкладку и открыть её адрес заново без параметров? Формы, черновики и другие данные страницы могут быть потеряны. Отмена сохраняет вкладку.").as_ptr(),wide("Повторная загрузка с потерей состояния").as_ptr(),MB_OKCANCEL|MB_DEFBUTTON2)!=IDOK{return;}
        if Self::unsettled()
            || self.matched(k) != Some(self.index)
            || self.tabs[i].nav != nav
            || !self.tabs[i]
                .flight
                .is_some_and(|f| f.ticket == ticket && f.phase == Phase::Unproven)
        {
            return;
        }
        let t = &mut self.tabs[i];
        if !t.view.as_ref().is_some_and(|v| v.close_confirmed().is_ok()) {
            self.note = "Закрытие не подтверждено; вкладка сохранена.".into();
            return;
        }
        t.view = None;
        t.view_epoch += 1;
        t.nav = 0;
        t.flight = None;
        t.url = location(&t.url).unwrap_or_default();
        self.retry(i);
    }
    unsafe fn resource_tick(&mut self) {
        let Some((total, free, commit)) = metrics::memory() else {
            return;
        };
        let now = self.clock.elapsed().as_secs();
        self.budget.observe(total, free, commit, now);
        if !self.office || Self::unsettled() {
            return;
        }
        let limit = self.warm_limit(total);
        let options: Vec<_> = (0..self.tabs.len())
            .filter(|i| self.tabs[*i].reader && self.tabs[*i].view.is_some())
            .map(|i| self.candidate(i))
            .collect();
        if let Some(i) = self
            .budget
            .next(&options, limit, now)
            .and_then(|id| self.locate(id))
        {
            if self.candidate(i).hold().is_none()
                && !Self::unsettled()
                && self.release_background(i, true)
            {
                self.budget.recorded(now);
                self.reclaims += 1;
            }
        }
    }
    unsafe fn release_background(&mut self, i: usize, auto: bool) -> bool {
        let check = self.candidate(i);
        if !check.background
            || !check.hidden
            || check.pending
            || check.pinned
            || check.silent != Some(true)
            || (auto && !check.safe)
            || Self::unsettled()
        {
            return false;
        }
        let t = &mut self.tabs[i];
        if !t.view.as_ref().is_some_and(|v| v.close_confirmed().is_ok()) {
            self.note = "WebView2 не подтвердил выгрузку; контроллер сохранён".into();
            return false;
        }
        t.view_epoch += 1;
        t.nav = 0;
        t.view = None;
        t.creating = false;
        if !t.reader {
            t.url = location(&t.url).unwrap_or_default();
            t.title.clear();
        }
        t.life.transition(State::Discarded);
        self.dirty();
        true
    }
    unsafe fn manual_discard(&mut self) {
        let i = self.index;
        let k = self.key(i);
        let n = self.tabs[i].nav;
        if self.tabs[i].life.state != State::Active
            || self.tabs[i].life.protection.pinned
            || self.tabs[i].view.as_ref().and_then(|v| v.audio().ok()) != Some(false)
        {
            self.note = "Выгрузка недоступна: вкладка защищена или не готова".into();
            return;
        }
        if MessageBoxW(self.h,wide("Выгрузить вкладку? Несохранённые формы, запросы и состояние приложения могут быть потеряны. Вернётся только адрес без параметров и фрагмента.").as_ptr(),wide("Выгрузка вкладки").as_ptr(),MB_OKCANCEL|MB_DEFBUTTON2)!=IDOK{return;}
        if Self::unsettled()
            || self.matched(k) != Some(self.index)
            || self.tabs[i].nav != n
            || self.tabs[i].life.state != State::Active
        {
            return;
        }
        if self.tabs.len() == 1 {
            self.add()
        } else {
            self.select(if i == 0 { 1 } else { i - 1 })
        }
        if self.matched(k) != Some(i) || self.tabs[i].nav != n || !self.release_background(i, false)
        {
            self.note = "Выгрузка отменена: состояние изменилось".into();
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
        if self.tabs[i].life.state == State::Restoring
            && self.tabs[i].view.is_none()
            && matches!(c, STOP | REFRESH | RELOAD)
        {
            self.tabs[i].creating = false;
            self.tabs[i].view_epoch += 1;
            self.tabs[i].life.transition(State::Failed);
            if self.starting && !self.tabs.iter().any(|t| t.life.state == State::Restoring) {
                self.starting = false;
                self.epoch += 1;
            }
            self.note = "Ожидание WebView2 отменено; F5: повторить.".into();
            if c != STOP {
                self.retry(i);
            }
            return;
        }
        if self.tabs[i].flight.is_some()
            && matches!(
                c,
                GO | SUBMIT | RELOAD | BACK | NEXT | STOP | REFRESH | SLEEP | DISCARD
            )
        {
            if matches!(c, STOP | REFRESH | RELOAD) {
                let was_unknown = self.tabs[i]
                    .flight
                    .is_some_and(|f| f.phase == Phase::Unproven);
                let awake = self.reconcile_suspend(i);
                if !awake && was_unknown && c != STOP {
                    self.offer_recreate(i);
                }
                return;
            }
            if self.tabs[i].flight.is_some_and(|f| f.blocks_display())
                || matches!(c, SLEEP | DISCARD)
            {
                self.note="Сон WebView2: Esc отменить ожидание, F5 проверить. Новая операция сна не запущена.".into();
                return;
            }
        }
        if matches!(c, shield_runtime::TOGGLE | shield_runtime::EXCEPT) {
            privacy::change(self, c);
            panels::refresh(self);
            return;
        }
        if c == shield_runtime::MANAGE {
            let origins: Vec<String> = self
                .shield
                .exceptions
                .borrow()
                .iter()
                .map(str::to_owned)
                .collect();
            if origins.is_empty() {
                self.note = "Исключений в этом сеансе нет".into();
            } else if let Some(o) = self.choose(&origins).and_then(|i| origins.get(i)) {
                self.shield.exceptions.borrow_mut().remove(o);
                self.note = "Исключение снято. Обновите страницу.".into();
            }
            panels::refresh(self);
            return;
        }
        if c == shield_runtime::SITE {
            self.command(SECTION + 4);
            return;
        }
        if self.panel_command(c) {
            return;
        }
        if self.native.page != Page::Document
            && matches!(
                c,
                GO | SUBMIT | BACK | NEXT | REFRESH | RELOAD | STOP | READER | ADD
            )
        {
            self.exit_page(false);
        }
        match c {
            FIND | START => {
                SetFocus(self.edit);
                SendMessageW(self.edit, 0xb1, 0, -1);
            }
            FIND_DOCUMENT => {
                if matches!(
                    self.native.page,
                    Page::Tabs | Page::Resources | Page::Bookmarks | Page::History
                ) {
                    SetFocus(GetDlgItem(self.h, SEARCH as i32));
                } else if self.native.page == Page::Document {
                    if let (Some(v), Some(env)) = (&self.current().view, &self.env) {
                        if v.find_bar(env, self.hwnd(), self.key(i)).is_err() {
                            self.note = "Поиск на странице недоступен в этом Runtime".into();
                        }
                    } else {
                        self.note = "Сначала откройте страницу".into();
                    }
                }
            }
            shield_runtime::ZOOM_IN | shield_runtime::ZOOM_OUT | shield_runtime::ZOOM_RESET
                if self.native.page == Page::Document =>
            {
                if let Some(v) = &self.tabs[i].view {
                    let origin = v.document.origin.borrow().clone();
                    match v.zoom(c) {
                        Ok(z) => {
                            self.note = format!("Масштаб вкладки: {:.0}%", 100.0 * z);
                            if let Some(o) = origin {
                                if (z - 1.0).abs() < 0.0001 {
                                    self.zoom_by_site.remove(&o);
                                } else if self.zoom_by_site.len() < 64
                                    || self.zoom_by_site.contains_key(&o)
                                {
                                    self.zoom_by_site.insert(o, z);
                                }
                                v.adjusted_zoom.set(true);
                            }
                        }
                        Err(_) => self.note = "WebView2 не подтвердил изменение масштаба".into(),
                    }
                }
            }
            FOCUS if self.native.page == Page::Document => {
                if let Some(v) = &self.current().view {
                    let _ = v
                        .ctrl
                        .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
            }
            MENU => {
                let menu = [
                    (SETTINGS, "Настройки"),
                    (shield_runtime::SITE, "О сайте"),
                    (MODE, "Режим ресурсов: Balanced / Office Lite"),
                    (shield_runtime::ZOOM_IN, "Увеличить страницу"),
                    (shield_runtime::ZOOM_OUT, "Уменьшить страницу"),
                    (shield_runtime::ZOOM_RESET, "Масштаб 100%"),
                    (APPEARANCE, "Внешний вид"),
                    (TAB_SEARCH, "Поиск вкладок"),
                    (REOPEN, "Вернуть закрытую вкладку"),
                    (BOOKMARKS, "Закладки"),
                    (MARK, "Добавить закладку"),
                    (HISTORY, "История"),
                    (PROFILE_PAGE, "Профили"),
                    (STATS, "Центр ресурсов"),
                    (PIN, "Закрепить / открепить"),
                    (SLEEP, "Приостановить вкладку…"),
                    (DISCARD, "Выгрузить вкладку…"),
                    (READER, "Локальная справка"),
                    (SESSION_MARK, "Сохранить полную ссылку до выхода…"),
                    (SESSION_OPEN, "Открыть ссылку сеанса"),
                    (HORIZONTAL, "Вкладки сверху"),
                    (VERTICAL, "Вкладки слева"),
                    (COLLAPSED, "Узкая панель вкладок"),
                ];
                let names = menu.map(|(_, s)| s.to_string());
                if let Some(i) = self.choose(&names) {
                    if let Some((id, _)) = menu.get(i) {
                        self.command(*id);
                    }
                }
            }
            REOPEN => {
                if let Some(u) = self.recent.pop() {
                    self.reopen_url(u)
                }
            }
            MARK => {
                if !self.guest {
                    if let Some(u) = location(&self.current().url) {
                        if self.current().url != u {
                            self.note =
                                "Закладка сохранит только путь, без параметров запроса и фрагмента"
                                    .into();
                        }
                        push_url(&mut self.prefs.bookmarks, u);
                        self.dirty()
                    }
                } else {
                    self.note = "Гость: закладки не сохраняются".into()
                }
            }
            SESSION_MARK => {
                if let Some(u) = browser_core::checked(&self.current().url) {
                    if MessageBoxW(self.h,wide(&format!("Полный адрес:\n{}\n\nЗапомнить только в памяти этого окна, до выхода? Параметры могут содержать секреты. Профиль и резервная копия его не получат.",u.as_str())).as_ptr(),wide("Временная ссылка").as_ptr(),MB_OKCANCEL|MB_DEFBUTTON2)==IDOK{push_url(&mut self.session_marks,u.into());self.note="Полный адрес доступен только до закрытия окна".into();}
                }
            }
            SESSION_OPEN => {
                let names: Vec<_> = self
                    .session_marks
                    .iter()
                    .enumerate()
                    .map(|(i, u)| format!("{} · {}", i + 1, location(u).unwrap_or_default()))
                    .collect();
                if let Some(u) = self
                    .choose(&names)
                    .and_then(|i| self.session_marks.get(i))
                    .cloned()
                {
                    self.reopen_url(u);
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
                    self.native.undo = None;
                    if c == CLEAR {
                        self.prefs.history.clear()
                    } else {
                        self.prefs.bookmarks.clear();
                        self.session_marks.clear()
                    }
                    self.clear_waiting = self.writer.is_some();
                    self.save();
                    self.note = if self.clear_waiting {
                        "Очистка ожидает записи на диск"
                    } else {
                        "Очистка не подтверждена: запись недоступна"
                    }
                    .into()
                }
            }
            ENGINE => {
                if let Some(v) = self.choose(&["Google", "DuckDuckGo", "Bing"].map(String::from)) {
                    self.prefs.search = v as u8;
                    self.dirty()
                }
            }
            THEME => {
                self.prefs.light = !ui::is_light();
                self.prefs.appearance.theme = u8::from(self.prefs.light);
                ui::set_light(self.prefs.light);
                let dark = i32::from(!self.prefs.light);
                DwmSetWindowAttribute(self.h, 20, (&dark as *const i32).cast(), 4);
                self.dirty();
            }
            PROFILE => {
                if self.tabs.iter().any(|t|t.view.is_some()) && MessageBoxW(self.h,wide("Открыть отдельное окно другого профиля? Активные вкладки останутся в этом окне.").as_ptr(),wide("Открытие профиля").as_ptr(),MB_OKCANCEL|MB_DEFBUTTON2)!=IDOK{return;}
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
            DISCARD => self.manual_discard(),
            READER => {
                if self.tabs.len() < MAX_TABS {
                    self.add();
                    let i = self.index;
                    self.tabs[i].reader = true;
                    self.navigate(i);
                }
            }
            RESET_MODE => {
                self.custom = false;
                self.office = false;
                self.policy();
                self.dirty();
            }
            CUSTOM | CUSTOM_TWO | CUSTOM_THREE => {
                self.custom_warm = match c {
                    CUSTOM_TWO => 2,
                    CUSTOM_THREE => 3,
                    _ => 1,
                };
                self.office = true;
                self.custom = true;
                self.policy();
                self.dirty();
            }
            MODE => {
                self.custom = false;
                self.office = !self.office;
                self.policy();
                self.dirty()
            }
            PIN => {
                let p = &mut self.tabs[i].life.protection;
                p.pinned = !p.pinned;
                if p.pinned {
                    if let Some(f) = &mut self.tabs[i].flight {
                        f.wake = true;
                    }
                }
                self.dirty();
                self.policy()
            }
            STATS => self.resources(),
            SLEEP => self.sleep(),
            GO | SUBMIT => {
                if let Some(url) = address_with(&text(self.edit), self.prefs.search) {
                    SetFocus(self.h);
                    if self.tabs[i].reader {
                        // Never turn a safe/locked controller into a controller for a live website.
                        // Open a separate ordinary tab; its state is unknown by construction.
                        self.reopen_url(url);
                    } else if let Some(v) = &self.tabs[i].view {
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
                if self.current().reader
                    && matches!(c, RELOAD | REFRESH)
                    && self.current().view.is_some()
                    && self.current().life.state != State::Loading
                {
                    self.navigate(i);
                } else if let Some(v) = &self.current().view {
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
            _ => {}
        }
    }
    unsafe fn inspector(&self) -> String {
        let mode = if self.office {
            if self.custom {
                "Custom"
            } else {
                "Office Lite"
            }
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
        let audio =
            cur.view
                .as_ref()
                .and_then(|v| v.audio().ok())
                .map_or("неизвестно", |b| {
                    if b {
                        "активен"
                    } else {
                        "нет"
                    }
                });
        let hint = cur
            .view
            .as_ref()
            .map(|v| v.hint_status())
            .unwrap_or_else(|| "Нет контроллера".into());
        let safe = self
            .tabs
            .iter()
            .filter(|t| t.reader && t.view.is_some())
            .count();
        let discarded = self
            .tabs
            .iter()
            .filter(|t| t.life.state == State::Discarded)
            .count();
        let protected = live - safe;
        let system = metrics::memory();
        let limit = self.warm_limit(system.map_or(0, |m| m.0));
        let mem=system.map_or_else(||"UNAVAILABLE".into(),|(total,free,commit)|format!("Система: всего {total} МиБ, доступно {free}, запас commit {commit}. Мягкий ориентир: {}.",if total<=4608 {"768–1024 МиБ; не лимит"}else{"не откалиброван"}));
        let inspect=format!("Вкладка: {:?}; закреплена: {}; звук: {}; ожидание сна: {}.\nФон: {} с. Блокировка: {}.",cur.life.state,cur.life.protection.pinned,audio,cur.life.pending,self.clock.elapsed().as_secs().saturating_sub(cur.idle_since),self.candidate(self.index).hold().unwrap_or("нет"));
        let message=format!("{}\n\nРежим: {mode}. Свободно ОЗУ: {free} МиБ.\nV03 live={live}; suspended={asleep}; discarded={discarded}; safe={safe}; protected={protected}; warm_limit={limit}; reclaims={}\n\nАвтовыгрузка: только встроенные неизменяемые карточки. Сайты защищены: редактирование и звонки неизвестны.\n{inspect}\n{hint}\n{mem}\nПроцессы профиля (SDK): {runtime_count}.",metrics::snapshot(),self.reclaims);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or_default();
        format!("{}\nЗамер завершён: Unix {stamp}.", message).replace('\n', "\r\n")
    }
    unsafe fn event(&mut self, e: Event) {
        match e {
            Event::InspectorReady(token) => {
                if !self.inspecting
                    || self.native.page != Page::Resources
                    || self.native.request != token
                {
                    return;
                }
                self.inspecting = false;
                self.native.report = self.inspector();
            }
            Event::Command(c) => self.command(c),
            Event::BoundTab(id, close) => {
                if let Some(index) = self.locate(id) {
                    if close {
                        self.close(index)
                    } else {
                        self.select(index)
                    }
                }
            }
            Event::Sound(k, playing) => {
                if let Some(i) = self.matched(k) {
                    let t = &mut self.tabs[i];
                    t.life.protection.sound = playing;
                    if playing {
                        if let Some(op) = t.flight.as_mut() {
                            op.wake = true;
                        }
                    }
                    if playing && t.life.state == State::Suspended {
                        let resumed = t.view.as_ref().is_some_and(|v| v.resume().is_ok());
                        if !resumed && t.flight.is_none() {
                            t.flight = Some(Flight::settled_failure(t.life.generation, t.nav));
                            self.note = "Возобновление не подтверждено; F5: проверить.".into();
                        }
                        t.life.transition(if !resumed {
                            State::Failed
                        } else if i == self.index && t.flight.is_none() {
                            State::Active
                        } else {
                            State::Background
                        });
                    }
                    self.policy();
                }
            }
            Event::ExportResult(ok) => {
                self.note = if ok {
                    "Настройки сохранены в новый JSON"
                } else {
                    "Экспорт не выполнен: файл существует или каталог недоступен"
                }
                .into();
            }
            Event::SaveError => {
                self.note = "Не удалось сохранить сессию. Проверьте доступ к диску".into()
            }
            Event::Accelerator(k, c) => {
                if self.native.page == Page::Document && self.matched(k) == Some(self.index) {
                    self.command(c)
                }
            }
            Event::Tick(1) => {
                KillTimer(self.h, 1);
                self.save();
                return;
            }
            Event::Tick(2) => {
                self.watchdog();
                if self.poll_mode_save() {
                    render(self);
                }
                if self.clear_waiting {
                    match self.writer.as_ref().map(Writer::status) {
                        Some(WriteStatus::Stored) => {
                            self.clear_waiting = false;
                            self.note = "Очистка подтверждена: снимок записан".into();
                            render(self);
                        }
                        Some(WriteStatus::Failed) | None => {
                            self.clear_waiting = false;
                            self.note = "Очистка на диске не подтверждена".into();
                            render(self);
                        }
                        _ => (),
                    }
                }
                if self.native.page == Page::Settings && self.native.section == 4 {
                    panels::refresh(self); // Only while the explicit inspector is open.
                }
                let old = self.reclaims;
                self.resource_tick();
                if old != self.reclaims {
                    render(self);
                }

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
                    if let Some(v) = c.and_then(|ctrl| {
                        match engine::attach(
                            self.hwnd(),
                            id,
                            ctrl.clone(),
                            self.env.as_ref()?,
                            self.shield.clone(),
                            self.tabs[i]
                                .reader
                                .then(|| engine::reader_uri(self.lab_cards)),
                        ) {
                            Ok(v) => Some(v),
                            Err(_) => {
                                let _ = ctrl.Close();
                                None
                            }
                        }
                    }) {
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
                    if let Some(op) = self.tabs[i].flight.as_mut() {
                        op.wake = true;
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
                    if self.tabs[i].nav == n && self.tabs[i].life.state == State::Loading {
                        let foreground = i == self.index
                            && !self.tabs[i].flight.is_some_and(|f| f.blocks_display());
                        self.tabs[i].life.transition(if !ok {
                            State::Failed
                        } else if foreground {
                            State::Active
                        } else {
                            State::Background
                        });
                        if i == self.index && !ok && self.note.is_empty() {
                            self.note = "Страница не загружена. Проверьте адрес и соединение".into()
                        }
                        if ok {
                            self.apply_site_zoom(i);
                            if let Some(start) = self.tabs[i].restoring_since.take() {
                                self.slow_restore = start.elapsed() > Duration::from_secs(2);
                            }
                            if !self.guest {
                                if let Some(u) = location(&self.tabs[i].url) {
                                    push_url(&mut self.prefs.history, u)
                                }
                            }
                            self.dirty()
                        }
                        self.policy();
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
                        self.tabs[i].flight = None;
                    }
                }
                self.note = "Сбой WebView2. Нажмите F5 для повторной загрузки".into()
            }
            Event::Slept(id, ticket, ok) => {
                if let Some(i) = self.matched(id) {
                    let Some(op) = self.tabs[i].flight else {
                        return;
                    };
                    if !op.accepts(ticket) {
                        return;
                    } // exact outstanding COM request; no newer operation can be disturbed
                    self.tabs[i].flight = None;
                    let exact = self.tabs[i].life.pending
                        && self.tabs[i].life.generation == ticket
                        && self.tabs[i].nav == op.nav;
                    let active = i == self.index;
                    let wake = !exact
                        || op.wake
                        || active
                        || self.tabs[i].life.protection.pinned
                        || self.tabs[i].view.as_ref().and_then(|v| v.audio().ok()) != Some(false);
                    let observed = self.tabs[i].view.as_ref().and_then(|v| v.suspended().ok());
                    let confirmed = ok && observed == Some(true);
                    let slept = exact && self.tabs[i].life.finish_sleep(ticket, confirmed);
                    // A callback or readback alone cannot establish that the controller is awake.
                    // If the operation is not accepted and awake isn't observed, establish a
                    // known state before leaving it in Background; do not make a newer ticket wake.
                    if wake || (!slept && observed != Some(false)) {
                        let resumed = self.tabs[i]
                            .view
                            .as_ref()
                            .is_some_and(|v| v.resume().is_ok());
                        if !resumed {
                            self.tabs[i].life.transition(State::Failed);
                            self.tabs[i].flight =
                                Some(Flight::settled_failure(ticket, self.tabs[i].nav));
                            self.note =
                                "Возобновление не подтверждено. F5: проверить без перезагрузки"
                                    .into();
                        } else if exact
                            || (op.phase == Phase::Unproven
                                && self.tabs[i].life.state == State::Failed)
                            || (active && self.tabs[i].life.state == State::Background)
                        {
                            self.tabs[i].life.transition(if active {
                                State::Active
                            } else {
                                State::Background
                            });
                        }
                    } else if !slept {
                        self.note = "Сон отменён или не подтверждён Runtime".into();
                    }
                    self.policy();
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
        run(std::env::args().skip(1).collect());
        CoUninitialize();
    }
}
unsafe fn run(args: Vec<String>) {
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
        zoom_by_site: Default::default(),
        shield: std::rc::Rc::new(shield_runtime::Profile::new(
            session.shield_enabled,
            qa.is_some(),
        )),
        h,
        native: Native::default(),
        edit: GetDlgItem(h, ADDRESS as i32),
        tabs: vec![Tab::new(1, String::new())],
        index: 0,
        serial: 1,
        profile: profile.clone(),
        env: None,
        starting: false,
        start_until: 0,
        epoch: 0,
        writer,
        prefs: session.clone(),
        guest: qa.is_some(),
        recent: Vec::new(),
        session_marks: Vec::new(),
        lab_cards: qa.is_some_and(|s| !s.is_empty()),
        office: session.office,
        pressure: Pressure::default(),
        custom: session.office && session.custom,
        custom_warm: usize::from(session.warm.clamp(1, 3)),
        slow_restore: false,
        reclaims: 0,
        budget: Budget::default(),
        clear_waiting: false,
        inspecting: false,
        clock: Instant::now(),
        note: load_note.into(),
    };
    if !session.tabs.is_empty() {
        app.tabs.clear();
        for (i, desc) in session.tabs.into_iter().enumerate() {
            let id = app.unique();
            let reader = matches!(desc, TabDescriptor::Guide { .. });
            let mut t = Tab::new(
                id,
                match desc {
                    TabDescriptor::Web { url } => url,
                    _ => String::new(),
                },
            );
            if reader {
                t.reader = true;
                t.life.transition(State::Discarded);
            }
            t.life.protection.pinned = session.pinned.get(i).copied().unwrap_or(false);
            app.tabs.push(t)
        }
        app.index = session.active.min(app.tabs.len() - 1);
        label(app.edit, &app.current().url);
    }

    if !session.appearance.startup_list && app.current().reader {
        app.select(app.index);
    }
    ShowWindow(h, SW_SHOW);
    if session.appearance.startup_list {
        app.command(TAB_SEARCH);
    } else {
        SetFocus(app.edit);
    }
    render(&app);
    SetTimer(h, 2, 2000, None);
    let mut cleanup_permitted = false;
    let mut msg = MSG::default();
    'outer: while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        let key = msg.wParam as u32;
        if ui::tab_input(&mut app, &msg) {
            render(&app);
            continue;
        }
        let command = if matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN)
            && (msg.hwnd == h || GetParent(msg.hwnd) == h && GetDlgCtrlID(msg.hwnd) > 0)
        {
            if key == 27 && app.native.page != Page::Document {
                Some(EXIT_PAGE)
            } else if key == 13 && matches!(GetDlgCtrlID(msg.hwnd) as usize, LIST | SEARCH) {
                Some(OPEN_ROW)
            } else if key == 13 && msg.hwnd == app.edit {
                Some(SUBMIT)
            } else if key == 9
                && msg.hwnd == app.edit
                && app.native.page == Page::Document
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
    #[ignore = "interactive fault harness: run through tests/watchdog_windows.py on disposable hosted Windows"]
    fn hosted_callbacks() {
        assert_eq!(
            std::env::var("RUNNER_ENVIRONMENT").as_deref(),
            Ok("github-hosted")
        );
        assert!(test_gate::enable());
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            run(vec!["--qa".into()]);
            CoUninitialize();
        }
    }
    #[test]
    fn keyboard() {
        assert_eq!(shortcut(84, true, false, false), Some(ADD));
        assert_eq!(shortcut(84, false, false, false), None);
        assert_eq!(shortcut(9, true, false, true), Some(LEFT))
    }
}
