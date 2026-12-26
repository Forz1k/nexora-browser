//! Native Settings section, never rendered by remote page script.
use crate::{shield_runtime::*, App};
use browser_core::shield::ShieldMode;

pub fn origin(a: &App) -> Option<String> {
    a.current().view.as_ref()?.document.origin.borrow().clone()
}
pub fn detail(a: &App) -> String {
    let origin = origin(a);
    let excepted = origin
        .as_deref()
        .is_some_and(|o| a.shield.exceptions.borrow().contains(o));
    let c = a.shield.counts.get();
    let adapter = match a.current().view.as_ref() {
        None => "нет открытой веб-страницы",
        Some(v) if v.document.hooked.get() => "HTTP(S) подключён",
        Some(_) if a.current().reader => "локальная справка",
        _ => "перехват недоступен в этом контроллере",
    };
    let runtime = a
        .env
        .as_ref()
        .and_then(|e| unsafe { crate::engine::version(e) })
        .unwrap_or_else(|| "не загружен".into());
    format!("Shield: {:?} · {} · {}\r\nИсточник: {}{} · TLS: состояние сертификата не проверено.\r\nBlocked: {} · разрешено по исключению: {} · вне покрытия: {} · ошибки блокировки: {}.\r\nТолько наблюдаемые HTTP(S) документа и фреймов, без service/shared workers. Разрешений устройствам нет. Загрузки запрещены. Исключения действуют до выхода. После изменения обновите страницу.\r\nWebView2: {} · {} · исключений в сеансе: {}.",
        a.shield.mode.get(),adapter,a.shield.rule_info(),origin.as_deref().unwrap_or("нет подтверждённой страницы"),
        if excepted {" · исключение до выхода"} else {""},c.blocked,c.excepted,c.unsupported,c.response_failed,runtime,if a.guest {"QA / гость"}else{"локальный профиль"},a.shield.exceptions.borrow().iter().count())
}
pub fn change(a: &mut App, command: usize) {
    if command == TOGGLE {
        let next = if a.shield.mode.get() == ShieldMode::Off {
            ShieldMode::Basic
        } else {
            ShieldMode::Off
        };
        a.shield.mode.set(next);
        a.shield.prepare();
        a.prefs.shield_enabled = next == ShieldMode::Basic;
        unsafe {
            a.dirty();
        }
        a.note = "Режим изменён. Для уже загруженных ресурсов обновите страницу.".into();
    } else if let Some(o) = origin(a) {
        let mut exc = a.shield.exceptions.borrow_mut();
        a.note = if exc.contains(&o) {
            exc.remove(&o);
            "Исключение снято. Обновите страницу."
        } else if exc.add(&o) {
            "Исключение добавлено только для этого источника до выхода. Обновите страницу."
        } else {
            "Не удалось добавить исключение: достигнут лимит или источник недоступен."
        }
        .into();
    } else {
        a.note = "Сначала откройте HTTP(S)-страницу с подтверждённым источником.".into();
    }
}
