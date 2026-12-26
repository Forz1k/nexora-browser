//! Platform-independent navigation, lifecycle and storage policy.
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};
use url::Url;

pub const MAX_TABS: usize = 100;
pub fn checked(value: &str) -> Option<Url> {
    if value.len() > 8192
        || value.contains(['\\', '\0'])
        || value
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
    {
        return None;
    }
    let u = Url::parse(value).ok()?;
    (matches!(u.scheme(), "http" | "https")
        && u.host().is_some()
        && u.username().is_empty()
        && u.password().is_none())
    .then_some(u)
}
pub fn address(raw: &str) -> Option<String> {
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
        Url::parse_with_params("https://www.google.com/search", &[("q", s)]).ok()?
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
#[derive(Default, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Session {
    pub urls: Vec<String>,
    pub office: bool,
}
impl Session {
    pub fn read(file: &Path) -> Self {
        if !fs::metadata(file).is_ok_and(|m| m.len() <= 1024 * 1024) {
            return Self::default();
        }
        let Ok(mut s) = serde_json::from_slice::<Self>(&fs::read(file).unwrap_or_default()) else {
            return Self::default();
        };
        s.urls = s
            .urls
            .iter()
            .filter_map(|u| location(u))
            .take(MAX_TABS - 1)
            .collect();
        s
    }
    pub fn save(&self, file: &Path) -> io::Result<()> {
        use io::Write;
        let clean = Self {
            urls: self
                .urls
                .iter()
                .filter_map(|u| location(u))
                .take(MAX_TABS - 1)
                .collect(),
            office: self.office,
        };
        let tmp = file.with_extension("tmp");
        let mut f = fs::File::create(&tmp)?;
        f.write_all(&serde_json::to_vec(&clean)?)?;
        f.sync_all()?;
        drop(f);
        fs::rename(tmp, file)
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
    #[test]
    fn recover_snapshot_and_ignore_partial_write() {
        let d = std::env::temp_dir().join(format!("nexora-test-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let f = d.join("session.json");
        fs::write(&f, "{").unwrap();
        assert_eq!(Session::read(&f), Session::default());
        let s = Session {
            urls: vec![
                "https://example.com/doc?token=test#private".into(),
                "data:x".into(),
            ],
            office: true,
        };
        s.save(&f).unwrap();
        fs::write(f.with_extension("tmp"), "half").unwrap();
        assert_eq!(Session::read(&f).urls, ["https://example.com/doc"]);
        Session::default().save(&f).unwrap();
        assert_eq!(Session::read(&f), Session::default());
        fs::remove_file(f).unwrap();
        fs::remove_dir(d).unwrap()
    }
}
