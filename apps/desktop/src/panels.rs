//! Native task pages. No document, renderer, navigation, script bridge or remote icon service.
use super::*;
pub const HORIZONTAL: usize = 40;
pub const VERTICAL: usize = 41;
pub const COLLAPSED: usize = 42;
pub const SETTINGS: usize = 43;
pub const APPEARANCE: usize = 44;
pub const ACCENT: usize = 45;
pub const INSPECT: usize = 46;
pub const DENSITY: usize = 47;
pub const MOTION: usize = 48;
pub const PROFILE_PAGE: usize = 49;
pub const TAB_SEARCH: usize = 50;
pub const STRIP_PREV: usize = 59;
pub const STRIP_NEXT: usize = 60;
pub const SEARCH: usize = 61;
pub const REPORT: usize = 62;
pub const EXIT_PAGE: usize = 63;
pub const LIST: usize = 64;
pub const OPEN_ROW: usize = 65;
pub const DELETE_ROW: usize = 66;
pub const UNDO: usize = 67;
pub const QUICK1: usize = 68;
pub const QUICK2: usize = 69;
pub const SHORTCUT_TAB: usize = 320;
pub const ACTION: usize = 340;
pub const ACTIONS: usize = 6;
pub const QUICK3: usize = 70;
pub const ROW_UP: usize = 76;
pub const ROW_DOWN: usize = 77;
pub const REFILTER: usize = 78;
pub const DRY_RUN: usize = 79;
pub const SORT: usize = 80;
pub const WIDTH: usize = 81;
pub const RESET_DESIGN: usize = 82;
pub const SYSTEM_THEME: usize = 83;
pub const EXPORT: usize = 84;
pub const FIND_DOCUMENT: usize = 85;
pub const STARTUP: usize = 86;
pub const SECTION: usize = 360;
pub const SUMMARY: usize = 91;
pub const FILTER_LABEL: usize = 95;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
pub enum Page {
    #[default]
    Document,
    Settings,
    Resources,
    History,
    Bookmarks,
    Tabs,
}
#[derive(Default)]
pub struct Native {
    pub page: Page,
    pub section: usize,
    pub first: std::cell::Cell<usize>,
    pub follow: std::cell::Cell<bool>,
    pub request: u32,
    pub report: String,
    pub sorted: bool,
    pub undo: Option<(Page, usize, String)>,
    pub generation: u64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Item {
    Tab(u64),
    Link(String),
}
thread_local! {static ITEMS:RefCell<Vec<(Item,String)>>=const{RefCell::new(Vec::new())};}
const SECTIONS: [&str; 7] = [
    "Основные",
    "Вкладки",
    "Внешний вид",
    "Производительность",
    "Конфиденциальность",
    "Профили",
    "О браузере",
];
pub fn section_name(i: usize) -> &'static str {
    SECTIONS.get(i).copied().unwrap_or(SECTIONS[0])
}
pub fn title(app: &App) -> (&'static str, &'static str) {
    match app.native.page {
        Page::Settings => ("Настройки", section_name(app.native.section)),
        Page::Resources => ("Центр ресурсов", "Вкладки и измерения Windows"),
        Page::History => ("История", "Только локальные адреса, без параметров запроса"),
        Page::Bookmarks => ("Закладки", "Быстрые ссылки этого профиля"),
        Page::Tabs => (
            "Все вкладки",
            "Поиск по названию или адресу без обращения к сети",
        ),
        _ => ("", ""),
    }
}
pub fn actions(app: &App) -> Vec<(usize, &'static str)> {
    match app.native.page {
        Page::Settings => match app.native.section {
            0 => vec![
                (ENGINE, "Поисковик…"),
                (BOOKMARKS, "Быстрые ссылки"),
                (TAB_SEARCH, "Вкладки сессии"),
                (STARTUP, "Стартовый экран"),
            ],
            1 => vec![
                (HORIZONTAL, "Сверху"),
                (VERTICAL, "Слева"),
                (COLLAPSED, "Узкая панель"),
                (WIDTH, "Ширина панели"),
                (DENSITY, "Плотность"),
            ],
            2 => vec![
                (THEME, "Светлая / тёмная"),
                (SYSTEM_THEME, "Системная"),
                (ACCENT, "Цвет акцента"),
                (MOTION, "Меньше движения"),
                (RESET_DESIGN, "Сброс оформления"),
                (EXPORT, "Экспорт JSON…"),
            ],
            3 => vec![
                (RESET_MODE, "Balanced"),
                (MODE, "Office Lite¹"),
                (CUSTOM, "1 карточка"),
                (CUSTOM_TWO, "2 карточки"),
                (CUSTOM_THREE, "3 карточки"),
                (STATS, "Центр ресурсов"),
            ],
            4 => vec![
                (CLEAR, "Очистить историю…"),
                (CLEAR_MARKS, "Очистить закладки…"),
                (SESSION_OPEN, "Ссылки сеанса"),
            ],
            5 => vec![(PROFILE, "Открыть профиль…")],
            _ => vec![(READER, "Локальная справка")],
        },
        Page::Resources => vec![
            (STATS, "Обновить"),
            (DRY_RUN, "Освободить…"),
            (SORT, "Порядок / имя"),
            (OPEN_ROW, "К вкладке"),
        ],
        Page::Bookmarks => vec![
            (OPEN_ROW, "Открыть"),
            (DELETE_ROW, "Удалить"),
            (UNDO, "Отменить"),
            (ROW_UP, "Выше"),
            (ROW_DOWN, "Ниже"),
        ],
        Page::History => vec![
            (OPEN_ROW, "Открыть"),
            (DELETE_ROW, "Удалить"),
            (UNDO, "Отменить"),
        ],
        Page::Tabs => vec![
            (OPEN_ROW, "Перейти"),
            (ROW_UP, "Выше"),
            (ROW_DOWN, "Ниже"),
            (SORT, "Порядок / имя"),
        ],
        _ => vec![],
    }
}
fn settings_detail(a: &App) -> String {
    let p = &a.prefs.appearance;
    match a.native.section{
 0=>format!("Поисковик: {}. Стартовый экран: {}.\r\nСессия восстанавливается без загрузки сайтов. Открытие страницы требует выбора вкладки.\r\nБыстрые ссылки на стартовой странице берутся из ваших закладок.",["Google","DuckDuckGo","Bing"].get(a.prefs.search as usize).unwrap_or(&"Google"),if p.startup_list{"список вкладок"}else{"последняя вкладка"}),
 1=>format!("Вкладки: {}. Ширина панели: {} DIP.\r\nCtrl+1…8 выбирает вкладку, Ctrl+9 — последнюю. Ctrl+Tab переключает по порядку.\r\nВ списке доступны поиск, переход и перемещение. Перетаскивание и средняя кнопка работают на заголовке вкладки.",["сверху","слева","узкая панель"][p.layout.min(2) as usize],p.width),
 2=>format!("Тема: {}. Акцент {} из 6. Плотность: {}.\r\nСокращение движения: {}. В этой версии нет постоянно работающих анимаций.\r\nСистемная высокая контрастность имеет приоритет над палитрой.",["тёмная","светлая","системная"][p.theme.min(2) as usize],p.accent+1,["обычная","компактная","свободная"][p.density.min(2) as usize],if p.reduced_motion{"включено"}else{"выключено"}),
 3=>format!("Режим: {:?}. Пользовательский бюджет: {}.\r\nБюджет мягкий; порог относится только к подходящим неизменяемым карточкам.\r\nОбычные сайты автоматически не выгружаются. ¹Нажатие переключает Office Lite / Balanced.",a.mode(),a.custom_warm),
 4=>"Загрузки файлов и внешние протоколы заблокированы. Пароли здесь не хранятся.\r\nТочные ссылки сохраняются только до закрытия окна и только после отдельного подтверждения.\r\nИстория и закладки не сохраняют query и fragment.".into(),
 5=>format!("Текущий профиль: {}.\r\nПрофили изолированы по каталогу. Переключение открывает отдельное окно другого профиля, не переносит вкладки и не закрывает это окно.",if a.guest{"тестовый / гостевой"}else{a.profile.file_name().and_then(|v|v.to_str()).unwrap_or("Основной")}),
 _=>"NEXORA Browser 0.4 · экспериментальная сборка\r\nWin32 / GDI и Microsoft Edge WebView2 Evergreen.\r\nОкно, адресная строка и настройки не являются веб-страницей.\r\nЭто не публичный релиз и не сертификация для клиентской Windows.".into()}
}
fn row_title(t: &Tab) -> String {
    let s = if !t.title.is_empty() {
        &t.title
    } else if !t.url.is_empty() {
        &t.url
    } else if t.reader {
        "Справка NEXORA"
    } else {
        "Новая вкладка"
    };
    design::chrome_label(s)
}
unsafe fn entries(a: &App) -> Vec<(Item, String)> {
    let needle = text(GetDlgItem(a.h, SEARCH as i32)).to_lowercase();
    let mut out: Vec<_> = match a.native.page {
        Page::Tabs | Page::Resources => a
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                row_title(t).to_lowercase().contains(&needle)
                    || t.url.to_lowercase().contains(&needle)
            })
            .map(|(i, t)| {
                let title = row_title(t);
                let name = if a.native.page == Page::Resources {
                    if t.url.is_empty() && !t.reader && t.view.is_none() {
                        format!("{} · Домашняя страница   ·   WebView не запущен", i + 1)
                    } else {
                        let state = match t.life.state {
                            State::Uninitialized => "не открыта",
                            State::Loading => "загрузка",
                            State::Active => "открыта",
                            State::Background => "в фоне",
                            State::Suspended => "приостановлена",
                            State::Discarded => "выгружена",
                            State::Restoring => "восстановление",
                            State::Failed => "ошибка",
                            State::Closing => "закрывается",
                        };
                        let guard = if t.life.protection.pinned {
                            "закреплена"
                        } else if t.flight.is_some() {
                            "ожидание"
                        } else if !t.reader {
                            "сайт защищён"
                        } else {
                            "локальная справка"
                        };
                        format!("{} · {}   ·   {}   ·   {}", i + 1, title, state, guard)
                    }
                } else {
                    format!(
                        "{}   {}{}",
                        i + 1,
                        if t.life.protection.pinned { "• " } else { "" },
                        title
                    )
                };
                (Item::Tab(t.id), name)
            })
            .collect(),
        Page::History | Page::Bookmarks => {
            let src = if a.native.page == Page::History {
                &a.prefs.history
            } else {
                &a.prefs.bookmarks
            };
            src.iter()
                .rev()
                .filter(|v| v.to_lowercase().contains(&needle))
                .map(|v| (Item::Link(v.clone()), design::chrome_label(v)))
                .collect()
        }
        _ => vec![],
    };
    if a.native.sorted && matches!(a.native.page, Page::Tabs | Page::Resources) {
        out.sort_by_key(|(item, _)| {
            if let Item::Tab(id) = item {
                a.locate(*id)
                    .map(|i| row_title(&a.tabs[i]).to_lowercase())
                    .unwrap_or_default()
            } else {
                String::new()
            }
        });
    }
    out
}
unsafe fn selected(h: HWND) -> Option<Item> {
    let i = SendMessageW(GetDlgItem(h, LIST as i32), LB_GETCURSEL, 0, 0);
    ITEMS.with_borrow(|rows| rows.get(usize::try_from(i).ok()?).map(|r| r.0.clone()))
}
pub unsafe fn refresh(a: &App) {
    if a.native.page == Page::Document {
        return;
    }
    let h = a.h;
    let list = GetDlgItem(h, LIST as i32);
    let rows = entries(a);
    if ITEMS.with_borrow(|old| *old != rows) {
        let prev = selected(h);
        SendMessageW(list, WM_SETREDRAW, 0, 0);
        SendMessageW(list, LB_RESETCONTENT, 0, 0);
        for (_, name) in &rows {
            SendMessageW(list, LB_ADDSTRING, 0, wide(name).as_ptr() as isize);
        }
        let choice = prev
            .and_then(|key| rows.iter().position(|r| r.0 == key))
            .unwrap_or_default();
        if !rows.is_empty() {
            SendMessageW(list, LB_SETCURSEL, choice, 0);
        }
        ITEMS.replace(rows);
        SendMessageW(list, WM_SETREDRAW, 1, 0);
        windows_sys::Win32::Graphics::Gdi::InvalidateRect(list, null(), 1);
    }
    let hint = match a.native.page {
        Page::Resources => a.native.report.clone(),
        Page::Settings => settings_detail(a),
        Page::Bookmarks | Page::History | Page::Tabs => {
            if ITEMS.with_borrow(|v| v.is_empty()) {
                "Совпадений нет. Поиск выполняется только в этом окне.".into()
            } else {
                "Выбери строку и нажми Enter, чтобы открыть. Поиск не отправляется в сеть.".into()
            }
        }
        _ => String::new(),
    };
    label(GetDlgItem(h, REPORT as i32), &hint);
    for (i, (_, name)) in actions(a).iter().enumerate() {
        label(GetDlgItem(h, (ACTION + i) as i32), name);
    }
}
impl App {
    pub unsafe fn exit_page(&mut self, focus: bool) {
        if self.native.page == Page::Resources {
            metrics::cancel();
            self.native.request = self.native.request.wrapping_add(1);
            self.inspecting = false;
        }
        self.native.page = Page::Document;
        self.policy();
        if focus {
            if let Some(v) = &self.current().view {
                let _ = v
                    .ctrl
                    .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
            } else {
                SetFocus(self.edit);
            }
        }
    }
    unsafe fn open_page(&mut self, page: Page) {
        if self.native.page != page {
            self.exit_page(false);
            self.native.page = page;
            self.native.generation = self.native.generation.wrapping_add(1);
            label(GetDlgItem(self.h, SEARCH as i32), "");
            self.policy();
        }
        render(self);
        SetFocus(GetDlgItem(
            self.h,
            if page == Page::Settings {
                (SECTION + self.native.section) as i32
            } else if page == Page::Resources {
                EXIT_PAGE as i32
            } else {
                SEARCH as i32
            },
        ));
    }
    pub unsafe fn panel_command(&mut self, c: usize) -> bool {
        if (ACTION..ACTION + ACTIONS).contains(&c) {
            if let Some(&(cmd, _)) = actions(self).get(c - ACTION) {
                self.command(cmd);
            }
            return true;
        }
        if (SECTION..SECTION + 7).contains(&c) {
            self.native.section = c - SECTION;
            self.open_page(Page::Settings);
            return true;
        }
        if (SHORTCUT_TAB..SHORTCUT_TAB + 9).contains(&c) {
            let i = if c == SHORTCUT_TAB + 8 {
                self.tabs.len() - 1
            } else {
                c - SHORTCUT_TAB
            };
            if i < self.tabs.len() {
                self.select(i);
            }
            return true;
        }
        let row = || selected(self.h);
        match c {
            STARTUP => {
                self.prefs.appearance.startup_list = !self.prefs.appearance.startup_list;
                self.dirty();
            }
            EXPORT => self.export_appearance(),
            EXIT_PAGE => self.exit_page(true),
            SETTINGS | APPEARANCE | PROFILE_PAGE => {
                self.native.section = match c {
                    APPEARANCE => 2,
                    PROFILE_PAGE => 5,
                    _ => 0,
                };
                self.open_page(Page::Settings)
            }
            HISTORY => self.open_page(Page::History),
            BOOKMARKS => self.open_page(Page::Bookmarks),
            TAB_SEARCH | ALL_TABS => self.open_page(Page::Tabs),
            INSPECT => self.command(STATS),
            HORIZONTAL | VERTICAL | COLLAPSED => {
                self.prefs.appearance.layout = (c - HORIZONTAL) as u8;
                self.native.follow.set(true);
                self.dirty();
            }
            ACCENT => {
                self.prefs.appearance.accent = (self.prefs.appearance.accent + 1) % 6;
                self.dirty();
            }
            MOTION => {
                self.prefs.appearance.reduced_motion = !self.prefs.appearance.reduced_motion;
                self.dirty();
            }
            DENSITY => {
                self.prefs.appearance.density = (self.prefs.appearance.density + 1) % 3;
                self.native.follow.set(true);
                self.dirty();
            }
            WIDTH => {
                self.prefs.appearance.width = match self.prefs.appearance.width {
                    0..=200 => 224,
                    201..=240 => 264,
                    _ => 184,
                };
                self.dirty();
            }
            RESET_DESIGN => {
                self.prefs.appearance = Default::default();
                self.prefs.light = false;
                self.dirty();
            }
            SYSTEM_THEME => {
                self.prefs.appearance.theme = 2;
                self.dirty();
            }
            REFILTER => (),
            SORT => self.native.sorted = !self.native.sorted,
            OPEN_ROW => match row() {
                Some(Item::Tab(id)) => {
                    if let Some(i) = self.locate(id) {
                        self.select(i);
                    }
                }
                Some(Item::Link(u)) if browser_core::checked(&u).is_some() => {
                    self.exit_page(false);
                    self.reopen_url(u);
                }
                _ => (),
            },
            ROW_UP | ROW_DOWN => {
                if let Some(item) = row() {
                    if let Item::Tab(id) = item {
                        if let Some(i) = self.locate(id) {
                            let j = if c == ROW_UP {
                                i.saturating_sub(1)
                            } else {
                                (i + 1).min(self.tabs.len() - 1)
                            };
                            self.move_tab(id, self.tabs[j].id);
                            self.native.sorted = false;
                        }
                    } else if let Item::Link(u) = item {
                        if self.native.page == Page::Bookmarks {
                            let list = &mut self.prefs.bookmarks;
                            if let Some(i) = list.iter().position(|v| v == &u) {
                                let j = if c == ROW_UP {
                                    (i + 1).min(list.len() - 1)
                                } else {
                                    i.saturating_sub(1)
                                };
                                list.swap(i, j);
                                self.dirty();
                            }
                        }
                    }
                }
            }
            DELETE_ROW => {
                if let Some(Item::Link(u)) = row() {
                    let page = self.native.page;
                    let src = if page == Page::History {
                        &mut self.prefs.history
                    } else if page == Page::Bookmarks {
                        &mut self.prefs.bookmarks
                    } else {
                        return true;
                    };
                    if let Some(i) = src.iter().position(|v| *v == u) {
                        src.remove(i);
                        self.native.undo = Some((page, i, u));
                        self.dirty();
                    }
                }
            }
            UNDO => {
                if let Some((page, i, u)) = self.native.undo.take() {
                    let src = if page == Page::History {
                        &mut self.prefs.history
                    } else {
                        &mut self.prefs.bookmarks
                    };
                    if !src.contains(&u) && src.len() < 100 {
                        src.insert(i.min(src.len()), u);
                        self.dirty();
                    }
                }
            }
            DRY_RUN => {
                let eligible: Vec<_> = (0..self.tabs.len())
                    .filter(|&i| self.tabs[i].view.is_some() && self.candidate(i).hold().is_none())
                    .map(|i| self.key(i))
                    .collect();
                let protected = self
                    .tabs
                    .iter()
                    .filter(|t| !t.reader && t.view.is_some())
                    .count();
                let ask=format!("Можно выгрузить встроенных карточек: {}. Обычные сайты защищены: {}.\nВыгрузить только перечисленные подходящие карточки?",eligible.len(),protected);
                if MessageBoxW(
                    self.h,
                    wide(&ask).as_ptr(),
                    wide("Предварительный расчёт").as_ptr(),
                    MB_OKCANCEL | MB_DEFBUTTON2,
                ) == IDOK
                    && !Self::unsettled()
                {
                    let mut n = 0;
                    for k in eligible {
                        if self
                            .matched(k)
                            .is_some_and(|i| self.release_background(i, true))
                        {
                            n += 1
                        }
                    }
                    self.reclaims += n;
                    self.native.report=format!("Фактически выгружено карточек: {n}. Сайты не изменены. Обновите измерение.");
                }
            }
            QUICK1 | QUICK2 | QUICK3 => {
                let n = if c == QUICK1 {
                    0
                } else if c == QUICK2 {
                    1
                } else {
                    2
                };
                if let Some(u) = self.prefs.bookmarks.iter().rev().nth(n).cloned() {
                    self.reopen_url(u);
                }
            }
            STRIP_PREV | STRIP_NEXT => {
                let g = ui::geometry(self);
                self.native.follow.set(false);
                let old = self.native.first.get();
                self.native.first.set(if c == STRIP_PREV {
                    old.saturating_sub(g.count)
                } else {
                    old.saturating_add(g.count)
                        .min(self.tabs.len().saturating_sub(g.count))
                });
            }
            _ => return false,
        }
        true
    }
    pub unsafe fn move_tab(&mut self, from: u64, to: u64) {
        if from == to {
            return;
        }
        let active = self.current().id;
        if let (Some(i), Some(j)) = (self.locate(from), self.locate(to)) {
            let t = self.tabs.remove(i);
            self.tabs.insert(j, t);
            self.index = self.locate(active).unwrap_or(0);
            self.native.follow.set(true);
            self.dirty();
        }
    }
    pub unsafe fn resources(&mut self) {
        let entering = self.native.page != Page::Resources;
        if entering {
            self.native.report = "Измеряю процессы этого окна…".into();
            self.open_page(Page::Resources);
        }
        if self.inspecting {
            return;
        }
        self.native.request = self.native.request.wrapping_add(1);
        let token = self.native.request;
        let hwnd = self.h as usize;
        let pids = self.env.as_ref().and_then(|e| engine::process_ids(e).ok());
        self.inspecting = metrics::request(pids, move || {
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd as HWND, &mut pid);
            if pid == std::process::id() {
                PostMessageW(hwnd as HWND, WM_APP + 3, token as usize, 0);
            }
        });
        if !self.inspecting {
            self.native.report = "Измерение ещё завершается; нажмите «Обновить».".into();
        }
    }
}

impl App {
    unsafe fn export_appearance(&mut self) {
        use std::{ffi::OsString, os::windows::ffi::OsStringExt};
        use windows_sys::Win32::UI::Controls::Dialogs::*;
        let filter = wide("JSON (*.json)\0*.json\0");
        let ext = wide("json");
        let title = wide("Экспорт настроек в новый локальный файл");
        let mut path = vec![0u16; 32768];
        let name = wide("NEXORA-settings.json");
        path[..name.len()].copy_from_slice(&name);
        let mut pick = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.h,
            lpstrFilter: filter.as_ptr(),
            lpstrFile: path.as_mut_ptr(),
            nMaxFile: path.len() as u32,
            lpstrTitle: title.as_ptr(),
            lpstrDefExt: ext.as_ptr(),
            Flags: OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_NODEREFERENCELINKS,
            ..Default::default()
        };
        if GetSaveFileNameW(&mut pick) == 0 {
            return;
        }
        let path = PathBuf::from(OsString::from_wide(
            &path[..path.iter().position(|v| *v == 0).unwrap_or(path.len())],
        ));
        let local = matches!(path.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)));
        if !local
            || path
                .extension()
                .and_then(|v| v.to_str())
                .is_none_or(|v| !v.eq_ignore_ascii_case("json"))
            || path.to_string_lossy()[2..].contains(':')
        {
            self.note = "Нужен новый локальный файл .json".into();
            return;
        }
        let mut snap = self.prefs.clone();
        snap.office = self.office;
        snap.custom = self.custom;
        snap.warm = self.custom_warm as u8;
        let Ok(payload) = snap.export_settings() else {
            self.note = "Не удалось подготовить настройки".into();
            return;
        };
        let hwnd = self.h as usize;
        let worker = std::thread::Builder::new()
            .name("export-settings".into())
            .spawn(move || {
                use std::io::Write;
                let wrote = (|| -> std::io::Result<()> {
                    for a in path.ancestors().skip(1) {
                        safe_entry(a)?;
                    }
                    let mut file = File::options().write(true).create_new(true).open(path)?;
                    file.write_all(&payload)?;
                    file.sync_all()
                })()
                .is_ok();
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd as HWND, &mut pid);
                if pid == std::process::id() {
                    PostMessageW(hwnd as HWND, WM_APP + 4, usize::from(wrote), 0);
                }
            });
        self.note = if worker.is_ok() {
            "Сохранение настроек…"
        } else {
            "Не удалось начать запись"
        }
        .into();
    }
}
