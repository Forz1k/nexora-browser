//! Platform-independent navigation, lifecycle and storage policy.
pub mod appearance_handoff;
pub mod resource;
pub mod shield;
mod storage;
pub mod watchdog;
pub use storage::{safe_entry, Appearance, GuideId, Session, TabDescriptor, WriteStatus, Writer};
use url::Url;

pub const MAX_TABS: usize = 100;
pub fn checked(value: &str) -> Option<Url> {
    if value.len() > 8192
        || value.contains(['\\', '\0'])
        || value
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
    {
        return None;
    }
    let u = Url::parse(value).ok()?;
    (u.as_str().len() <= 8192
        && matches!(u.scheme(), "http" | "https")
        && u.host().is_some()
        && u.username().is_empty()
        && u.password().is_none())
    .then_some(u)
}
pub fn frame_allowed(raw: &str) -> bool {
    matches!(raw, "about:blank" | "about:srcdoc")
        || checked(raw).is_some()
        || raw
            .strip_prefix("blob:")
            .is_some_and(|s| checked(s).is_some())
}
pub fn address(raw: &str) -> Option<String> {
    address_with(raw, 0)
}
pub fn address_with(raw: &str, provider: u8) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() || s.len() > 4096 || s.contains('\\') || s.chars().any(char::is_control) {
        return None;
    }
    let prefix = s.split(['/', '?', '#']).next()?;
    let authority = prefix.rsplit_once(':').is_some_and(|(host, port)| {
        (host.contains('.') || host == "localhost" || host.ends_with(']'))
            && port.parse::<u16>().is_ok()
    });
    let url = if prefix.contains(':') && !authority {
        if !(s.to_ascii_lowercase().starts_with("https://")
            || s.to_ascii_lowercase().starts_with("http://"))
        {
            return None;
        }
        checked(s)?
    } else if !s.contains(' ')
        && (authority || prefix.contains('.') || prefix == "localhost" || prefix.starts_with('['))
    {
        checked(&format!("https://{s}"))?
    } else {
        if s.contains('@') || s.starts_with('/') {
            return None;
        }
        Url::parse_with_params(
            match provider {
                1 => "https://duckduckgo.com/",
                2 => "https://www.bing.com/search",
                _ => "https://www.google.com/search",
            },
            &[("q", s)],
        )
        .ok()?
    };
    checked(url.as_str()).map(Into::into)
}
pub fn location(value: &str) -> Option<String> {
    let mut url = checked(value)?;
    url.set_fragment(None);
    url.set_query(None);
    Some(url.into())
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Uninitialized,
    Loading,
    Active,
    Background,
    Suspended,
    Discarded,
    Restoring,
    Failed,
    Closing,
}
#[derive(Clone, Copy, Default, Debug)]
pub struct Protection {
    pub pinned: bool,
    pub sound: bool,
    pub busy: bool,
}
#[derive(Debug)]
pub struct Lifecycle {
    pub state: State,
    pub protection: Protection,
    pub generation: u64,
    pub pending: bool,
}
impl Default for Lifecycle {
    fn default() -> Self {
        Self {
            state: State::Uninitialized,
            protection: Protection::default(),
            generation: 0,
            pending: false,
        }
    }
}
impl Lifecycle {
    pub fn transition(&mut self, state: State) {
        if self.state == State::Closing {
            return;
        }
        self.state = state;
        self.generation += 1;
        self.pending = false;
    }
    pub fn request_sleep(&mut self) -> Option<u64> {
        if self.state != State::Background
            || self.pending
            || self.protection.pinned
            || self.protection.sound
            || self.protection.busy
        {
            return None;
        }
        self.generation += 1;
        self.pending = true;
        Some(self.generation)
    }
    pub fn finish_sleep(&mut self, ticket: u64, ok: bool) -> bool {
        if !self.pending || ticket != self.generation || self.state != State::Background {
            return false;
        }
        self.pending = false;
        let ok = ok && !(self.protection.sound || self.protection.busy || self.protection.pinned);
        if ok {
            self.transition(State::Suspended)
        }
        ok
    }
}
#[derive(Default, Debug)]
pub struct Pressure {
    pub low: bool,
    last_change: Option<u64>,
}
impl Pressure {
    pub fn update(&mut self, free_mib: u64, now_secs: u64) {
        if self
            .last_change
            .is_some_and(|s| now_secs.saturating_sub(s) < 30)
        {
            return;
        }
        if (!self.low && free_mib < 512) || (self.low && free_mib > 1024) {
            self.low = !self.low;
            self.last_change = Some(now_secs)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_external_protocols() {
        for u in [
            "file:///C:/test",
            "DATA:text/html,hi",
            "javascript:alert(1)",
            "blob:https://example.org",
            "mailto:x@x",
            "ms-settings:display",
            "about:blank",
            "https://user:pw@host",
            "https://a\\@b",
            "https://h/\u{202e}",
            "//other",
            "custom:8080",
            "https://a\nb",
        ] {
            assert!(address(u).is_none(), "{u}");
            assert!(checked(u).is_none(), "{u}")
        }
    }
    #[test]
    fn international_and_search() {
        assert_eq!(
            address("пример.рф").unwrap(),
            "https://xn--e1afmkfd.xn--p1ai/"
        );
        assert_eq!(
            address("foo & бар").unwrap(),
            "https://www.google.com/search?q=foo+%26+%D0%B1%D0%B0%D1%80"
        );
        assert_eq!(
            address("localhost:9000").unwrap(),
            "https://localhost:9000/"
        );
        assert_eq!(
            address("http://127.0.0.1:8080/a").unwrap(),
            "http://127.0.0.1:8080/a"
        )
    }
    #[test]
    fn late_sleep_cannot_revive() {
        for next in [State::Active, State::Closing, State::Loading, State::Failed] {
            let mut l = Lifecycle::default();
            l.transition(State::Background);
            let ticket = l.request_sleep().unwrap();
            assert!(l.request_sleep().is_none());
            l.transition(next);
            assert!(!l.finish_sleep(ticket, true));
            assert_eq!(l.state, next)
        }
    }
    #[test]
    fn protection_and_explicit_sleep() {
        let mut l = Lifecycle::default();
        l.transition(State::Active);
        assert!(l.request_sleep().is_none());
        l.transition(State::Background);
        for n in 0..3 {
            l.protection = Protection {
                sound: n == 0,
                pinned: n == 1,
                busy: n == 2,
            };
            assert!(l.request_sleep().is_none())
        }
        l.protection = Protection::default();
        let t = l.request_sleep().unwrap();
        assert!(l.finish_sleep(t, true));
        assert!(!l.finish_sleep(t, true));
        assert_eq!(l.state, State::Suspended)
    }
    #[test]
    fn seeded_interleavings() {
        for seed in 1u64..=1024 {
            let mut rng = seed;
            let mut l = Lifecycle::default();
            l.transition(State::Background);
            let mut tickets = Vec::new();
            for _ in 0..96 {
                rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
                match (rng >> 48) % 7 {
                    0 => l.transition(State::Active),
                    1 => l.transition(State::Background),
                    2 => l.transition(State::Loading),
                    3 => {
                        if let Some(t) = l.request_sleep() {
                            tickets.push(t)
                        }
                    }
                    4 if !tickets.is_empty() => {
                        let t = tickets[(rng as usize) % tickets.len()];
                        let expected = l.pending
                            && l.generation == t
                            && l.state == State::Background
                            && !l.protection.sound
                            && !l.protection.busy
                            && !l.protection.pinned;
                        assert_eq!(l.finish_sleep(t, true), expected);
                    }
                    5 => l.protection.sound = !l.protection.sound,
                    _ => l.transition(State::Failed),
                }
            }
        }
    }
    #[test]
    fn protected_completion_and_frames() {
        let mut l = Lifecycle::default();
        l.transition(State::Background);
        let t = l.request_sleep().unwrap();
        l.protection.sound = true;
        assert!(!l.finish_sleep(t, true));
        assert_eq!(l.state, State::Background);
        assert!(!l.pending);
        for v in [
            "file:///tmp/x",
            "data:text/plain,x",
            "blob:file:///x",
            "custom:open",
        ] {
            assert!(!frame_allowed(v));
        }
        for v in [
            "about:blank",
            "about:srcdoc",
            "https://example.org/",
            "blob:https://example.org/a",
        ] {
            assert!(frame_allowed(v));
        }
    }
    #[test]
    fn pressure_hysteresis() {
        let mut p = Pressure::default();
        p.update(450, 0);
        p.update(1200, 5);
        assert!(p.low);
        p.update(900, 40);
        assert!(p.low);
        p.update(1500, 41);
        assert!(!p.low)
    }
}
