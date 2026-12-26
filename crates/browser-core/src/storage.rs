//! Small, versioned, bounded snapshots. Only the single profile writer may call save.
use crate::{location, MAX_TABS};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc, Condvar, Mutex,
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
// Three lists of <=100 canonical URLs, each <=8192 bytes, plus JSON.
const LIMIT: usize = 3 * 1024 * 1024;
static SERIAL: AtomicU64 = AtomicU64::new(0);
/// No URL or user-controlled payload exists in the internal guide variant.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TabDescriptor {
    Home,
    Guide { id: GuideId },
    Web { url: String },
}
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GuideId {
    GettingStarted,
}
impl TabDescriptor {
    pub fn from_live(guide: bool, url: &str) -> Self {
        if guide {
            Self::Guide {
                id: GuideId::GettingStarted,
            }
        } else {
            location(url).map_or(Self::Home, |url| Self::Web { url })
        }
    }
    fn sanitized(&self) -> Option<Self> {
        match self {
            Self::Web { url } => location(url).map(|url| Self::Web { url }),
            _ => Some(self.clone()),
        }
    }
}
/// Numeric UI selectors are validated at the persistence boundary, not used as array indices.
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Appearance {
    pub startup_list: bool,
    pub layout: u8,
    pub width: u16,
    pub density: u8,
    pub accent: u8,
    pub reduced_motion: bool,
    pub theme: u8,
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            startup_list: false,
            layout: 0,
            width: 224,
            density: 0,
            accent: 0,
            reduced_motion: false,
            theme: 0,
        }
    }
}
impl Appearance {
    pub fn validated(self) -> Self {
        Self {
            startup_list: self.startup_list,
            layout: if self.layout <= 2 { self.layout } else { 0 },
            width: if (160..=360).contains(&self.width) {
                self.width
            } else {
                224
            },
            density: if self.density <= 2 { self.density } else { 0 },
            accent: if self.accent <= 5 { self.accent } else { 0 },
            reduced_motion: self.reduced_motion,
            theme: if self.theme <= 2 { self.theme } else { 0 },
        }
    }
}
fn is_false(value: &bool) -> bool {
    !*value
}
fn one() -> u8 {
    1
}
#[derive(Default, Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Session {
    // When filtering is off, continue writing the compatible V3 schema.
    #[serde(default, skip_serializing_if = "is_false")]
    pub shield_enabled: bool,
    pub version: u8,
    pub tabs: Vec<TabDescriptor>,
    pub office: bool,
    #[serde(default)]
    pub active: usize,
    #[serde(default)]
    pub pinned: Vec<bool>,
    #[serde(default)]
    pub history: Vec<String>,
    #[serde(default)]
    pub bookmarks: Vec<String>,
    #[serde(default)]
    pub search: u8,
    #[serde(default)]
    pub light: bool,
    #[serde(default)]
    pub custom: bool,
    #[serde(default = "one")]
    pub warm: u8,
    #[serde(default)]
    pub appearance: Appearance,
}
/// Accepted historical wire formats only; no string (including a data URI) infers a guide.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Legacy {
    #[serde(default, rename = "version")]
    _version: u8,
    urls: Vec<String>,
    office: bool,
    #[serde(default)]
    active: usize,
    #[serde(default)]
    pinned: Vec<bool>,
    #[serde(default)]
    history: Vec<String>,
    #[serde(default)]
    bookmarks: Vec<String>,
    #[serde(default)]
    search: u8,
    #[serde(default)]
    light: bool,
}
fn bad() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid snapshot")
}
fn clean_list(v: &[String], limit: usize) -> Vec<String> {
    v.iter().filter_map(|u| location(u)).take(limit).collect()
}
impl Session {
    pub fn clean(&self) -> Self {
        let mut tabs = Vec::new();
        let mut pins = Vec::new();
        let mut active = 0;
        for (i, t) in self.tabs.iter().take(MAX_TABS).enumerate() {
            if let Some(clean) = t.sanitized() {
                if i <= self.active {
                    active = tabs.len();
                }
                tabs.push(clean);
                pins.push(self.pinned.get(i).copied().unwrap_or(false));
            }
        }
        Self {
            version: if self.shield_enabled { 4 } else { 3 },
            shield_enabled: self.shield_enabled,
            tabs,
            active,
            office: self.office,
            pinned: pins,
            history: clean_list(&self.history, 100),
            bookmarks: clean_list(&self.bookmarks, 100),
            search: self.search.min(2),
            light: self.light,
            custom: self.office && self.custom,
            warm: if (1..=3).contains(&self.warm) {
                self.warm
            } else {
                1
            },
            appearance: self.appearance.validated(),
        }
    }
    /// Export contains configuration only: no URL, history, bookmark, tab, profile path, or title.
    pub fn export_settings(&self) -> io::Result<Vec<u8>> {
        let s = self.clean();
        Ok(serde_json::to_vec_pretty(&serde_json::json!({
            "version":1,"appearance":s.appearance,"office":s.office,"custom":s.custom,"warm":s.warm,"search":s.search
        }))?)
    }
    fn parse(bytes: &[u8]) -> io::Result<Self> {
        let v: serde_json::Value = serde_json::from_slice(bytes)?;
        let version = match v.get("version") {
            Some(val) => val.as_u64().ok_or_else(bad)?,
            None => 1,
        };
        let mut s: Self = match version {
            1 | 2 => {
                let mut old: Legacy = serde_json::from_value(v)?;
                if old.urls.len() > MAX_TABS || old.pinned.len() > MAX_TABS {
                    return Err(bad());
                }
                if version == 1 {
                    old.urls.truncate(MAX_TABS - 1);
                    old.urls.insert(0, String::new());
                    old.active = 0;
                    old.pinned.clear();
                }
                Self {
                    tabs: old
                        .urls
                        .into_iter()
                        .map(|url| {
                            if url.is_empty() {
                                TabDescriptor::Home
                            } else {
                                TabDescriptor::Web { url }
                            }
                        })
                        .collect(),
                    active: old.active,
                    pinned: old.pinned,
                    history: old.history,
                    bookmarks: old.bookmarks,
                    office: old.office,
                    search: old.search,
                    light: old.light,
                    appearance: Appearance {
                        theme: u8::from(old.light),
                        ..Appearance::default()
                    },
                    ..Self::default()
                }
            }
            3 | 4 => serde_json::from_value(v)?,
            0 => return Err(bad()),
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "newer session version",
                ))
            }
        };
        // The pre-Shield format cannot express consent (even if a producer writes a
        // new-looking field into the old version).
        if version < 4 {
            s.shield_enabled = false;
        }
        if s.tabs.len() > MAX_TABS
            || s.history.len() > 100
            || s.bookmarks.len() > 100
            || s.pinned.len() > MAX_TABS
        {
            return Err(bad());
        }
        Ok(s.clean())
    }
    pub fn load(file: &Path) -> io::Result<(Self, bool)> {
        match read_one(file).and_then(|b| Self::parse(&b)) {
            Ok(s) => Ok((s, false)),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound
                        | io::ErrorKind::InvalidData
                        | io::ErrorKind::UnexpectedEof
                ) =>
            {
                match read_one(&file.with_extension("bak")).and_then(|b| Self::parse(&b)) {
                    Ok(s) => Ok((s, true)),
                    Err(b)
                        if b.kind() == io::ErrorKind::NotFound
                            && e.kind() == io::ErrorKind::NotFound =>
                    {
                        Ok((Self::default(), false))
                    }
                    Err(b) if b.kind() == io::ErrorKind::NotFound => Err(e),
                    Err(b) => Err(b),
                }
            }
            Err(e) => Err(e),
        }
    }
    pub fn save(&self, file: &Path) -> io::Result<()> {
        self.save_with(file, replace_blob)
    }
    // A single replacement primitive is injectable for phase-specific fault tests.
    // Success means both file replacements completed, not a hardware power-loss guarantee.
    fn save_with(
        &self,
        file: &Path,
        mut replace: impl FnMut(&Path, &[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        let cleaned = self.clean();
        let bytes = serde_json::to_vec(&cleaned)?;
        if bytes.len() > LIMIT {
            return Err(bad());
        }
        let backup = file.with_extension("bak");
        // Never rotate over a future version, even if the primary is currently readable.
        // An unavailable backup is also an error, not permission to overwrite it.
        match read_one(&backup).and_then(|b| Self::parse(&b)) {
            Ok(_) => (),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound
                        | io::ErrorKind::InvalidData
                        | io::ErrorKind::UnexpectedEof
                ) => {}
            Err(e) => return Err(e),
        }
        let prior = match read_one(file).and_then(|b| Self::parse(&b)) {
            Ok(s) => Some(s),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::InvalidData
                        | io::ErrorKind::UnexpectedEof
                        | io::ErrorKind::NotFound
                ) =>
            {
                match read_one(&backup).and_then(|b| Self::parse(&b)) {
                    Ok(s) => Some(s),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                    Err(e) => return Err(e),
                }
            }
            Err(e) => return Err(e),
        };
        if let Some(mut valid) = prior {
            // A clear must survive both a new commit and recovery from an existing backup.
            valid.history.retain(|u| cleaned.history.contains(u));
            valid.bookmarks.retain(|u| cleaned.bookmarks.contains(u));
            replace(&backup, &serde_json::to_vec(&valid)?)?;
        }
        replace(file, &bytes)
    }
}
pub fn safe_entry(p: &Path) -> io::Result<()> {
    let m = fs::symlink_metadata(p)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "reparse point",
            ));
        }
    }
    if m.file_type().is_symlink() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "symbolic link",
        ));
    }
    Ok(())
}
fn read_one(p: &Path) -> io::Result<Vec<u8>> {
    safe_entry(p)?;
    let f = File::open(p)?;
    if !f.metadata()?.is_file() {
        return Err(bad());
    }
    let mut b = Vec::new();
    f.take((LIMIT + 1) as u64).read_to_end(&mut b)?;
    if b.len() > LIMIT {
        return Err(bad());
    }
    Ok(b)
}
fn replace_blob(dst: &Path, b: &[u8]) -> io::Result<()> {
    match safe_entry(dst) {
        Ok(()) => (),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e),
    }
    let temp = dst.with_extension(format!(
        "writing-{}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        SERIAL.fetch_add(1, Ordering::Relaxed)
    ));
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temp)?;
    let result = (|| {
        f.write_all(b)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&temp, dst)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}
#[derive(Default)]
struct Slot {
    pending: Option<(u64, Session)>,
    stop: bool,
    latest: u64,
    result: Option<(u64, io::Result<()>)>,
}
/// Latest requested snapshot outcome; Pending is never a successful durable clear.
/// Stored means the file replacement sequence returned success; it is not proof
/// against device firmware/power failure.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WriteStatus {
    Idle,
    Pending,
    Stored,
    Failed,
}
/// UI enqueues into a latest-only slot; file I/O never holds the mutex or touches COM.
pub struct Writer {
    slot: Arc<(Mutex<Slot>, Condvar)>,
    done: mpsc::Receiver<()>,
    last: u64,
}
impl Writer {
    pub fn start(
        path: PathBuf,
        guard: Arc<File>,
        on_error: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        Self::spawn(move |s| {
            let _keep = &guard;
            let r = s.save(&path);
            if r.is_err() {
                on_error()
            }
            r
        })
    }
    fn spawn(
        mut write: impl FnMut(&Session) -> io::Result<()> + Send + 'static,
    ) -> io::Result<Self> {
        let slot = Arc::new((Mutex::new(Slot::default()), Condvar::new()));
        let worker = slot.clone();
        let (tx, done) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("session-writer".into())
            .spawn(move || {
                let (m, c) = &*worker;
                loop {
                    let mut q = m.lock().unwrap_or_else(|e| e.into_inner());
                    while q.pending.is_none() && !q.stop {
                        q = c.wait(q).unwrap_or_else(|e| e.into_inner());
                    }
                    let Some((n, s)) = q.pending.take() else {
                        break;
                    };
                    drop(q);
                    let r = write(&s);
                    let mut q = m.lock().unwrap_or_else(|e| e.into_inner());
                    q.result = Some((n, r));
                    q.latest = n;
                }
                let _ = tx.send(());
            })?;
        Ok(Self {
            slot,
            done,
            last: 0,
        })
    }
    pub fn submit(&mut self, s: Session) {
        let (m, c) = &*self.slot;
        let mut q = m.lock().unwrap_or_else(|e| e.into_inner());
        if !q.stop {
            self.last += 1;
            q.pending = Some((self.last, s));
            c.notify_one()
        }
    }
    pub fn status(&self) -> WriteStatus {
        if self.last == 0 {
            return WriteStatus::Idle;
        }
        let q = self.slot.0.lock().unwrap_or_else(|e| e.into_inner());
        if q.latest < self.last {
            return WriteStatus::Pending;
        }
        match q.result.as_ref() {
            Some((n, Ok(()))) if *n == self.last => WriteStatus::Stored,
            _ => WriteStatus::Failed,
        }
    }
    pub fn error(&self) -> bool {
        self.slot
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .result
            .as_ref()
            .is_some_and(|(_, r)| r.is_err())
    }
    pub fn finish(self, timeout: Duration) -> io::Result<()> {
        {
            let (m, c) = &*self.slot;
            let mut q = m.lock().unwrap_or_else(|e| e.into_inner());
            q.stop = true;
            c.notify_one();
        }
        self.done
            .recv_timeout(timeout)
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "writer deadline"))?;
        let mut q = self.slot.0.lock().unwrap_or_else(|e| e.into_inner());
        if q.latest != self.last {
            return Err(bad());
        }
        q.result.take().map_or(Ok(()), |(_, r)| r)
    }
}
impl Drop for Writer {
    fn drop(&mut self) {
        let (m, c) = &*self.slot;
        let mut q = m.lock().unwrap_or_else(|e| e.into_inner());
        q.stop = true;
        c.notify_one()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn dir() -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "nb-store-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        p
    }
    fn sess(u: &str) -> Session {
        Session {
            tabs: vec![TabDescriptor::Home, TabDescriptor::Web { url: u.into() }],
            active: 1,
            pinned: vec![false, true],
            ..Default::default()
        }
    }
    #[test]
    fn roundtrip_and_lkg() {
        let d = dir();
        let f = d.join("s.json");
        let a = sess("https://a.org/a?t=private#f");
        a.save(&f).unwrap();
        let b = sess("https://b.org/");
        b.save(&f).unwrap();
        fs::write(&f, "{").unwrap();
        assert_eq!(Session::load(&f).unwrap(), (a.clean(), true));
        b.save(&f).unwrap();
        assert_eq!(Session::load(&f).unwrap(), (b.clean(), false));
        assert!(!fs::read_to_string(f.with_extension("bak"))
            .unwrap()
            .contains("private"));
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn future_preserved() {
        let d = dir();
        let f = d.join("s.json");
        let v = r#"{"version":99}"#;
        fs::write(&f, v).unwrap();
        assert!(Session::load(&f).is_err());
        assert!(sess("https://a.org/").save(&f).is_err());
        assert_eq!(fs::read_to_string(f).unwrap(), v);
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn preserve_future_backup_even_with_valid_primary() {
        let d = dir();
        let f = d.join("s.json");
        let a = sess("https://a.org/");
        a.save(&f).unwrap();
        let future = br#"{"version":99}"#;
        fs::write(f.with_extension("bak"), future).unwrap();
        assert_eq!(Session::load(&f).unwrap().0, a.clean());
        assert_eq!(
            sess("https://b.org/").save(&f).unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
        assert_eq!(fs::read(f.with_extension("bak")).unwrap(), future);
        assert_eq!(Session::load(&f).unwrap().0, a.clean());
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn fault_during_clear_does_not_claim_success_and_keeps_primary() {
        for phase in [0, 1] {
            let d = dir();
            let f = d.join("s.json");
            let mut a = sess("https://a.org/");
            a.history = vec!["https://forget.org/".into()];
            a.bookmarks = vec!["https://keep.org/".into()];
            a.save(&f).unwrap();
            a.save(&f).unwrap();
            let original = fs::read(&f).unwrap();
            let mut b = a.clone();
            b.history.clear();
            let mut calls = 0;
            let err = b.save_with(&f, |p, bytes| {
                let current = calls;
                calls += 1;
                if current == phase {
                    return Err(io::Error::other("injected replacement failure"));
                }
                replace_blob(p, bytes)
            });
            assert!(err.is_err());
            assert_eq!(fs::read(&f).unwrap(), original);
            assert_eq!(Session::load(&f).unwrap().0, a.clean());
            if phase == 1 {
                // Backup is already scrubbed; primary is unchanged and operation failed.
                let backup = Session::parse(&fs::read(f.with_extension("bak")).unwrap()).unwrap();
                assert!(backup.history.is_empty());
                assert_eq!(backup.bookmarks, a.bookmarks);
            }
            b.save(&f).unwrap();
            fs::write(&f, b"{").unwrap();
            assert!(Session::load(&f).unwrap().0.history.is_empty());
            fs::remove_dir_all(d).unwrap();
        }
    }
    #[test]
    fn latest_write_status_is_not_an_old_success() {
        let (entered_tx, entered_rx) = mpsc::sync_channel(1);
        let (next_tx, next_rx) = mpsc::sync_channel(1);
        let mut count = 0;
        let mut w = Writer::spawn(move |_| {
            count += 1;
            entered_tx.send(count).unwrap();
            if count == 2 {
                next_rx.recv().unwrap();
                return Err(io::Error::other("test failure"));
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(w.status(), WriteStatus::Idle);
        w.submit(sess("first"));
        assert_eq!(entered_rx.recv_timeout(Duration::from_secs(3)).unwrap(), 1);
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while w.status() != WriteStatus::Stored && std::time::Instant::now() < deadline {
            thread::yield_now()
        }
        assert_eq!(w.status(), WriteStatus::Stored);
        w.submit(sess("second"));
        assert_eq!(entered_rx.recv_timeout(Duration::from_secs(3)).unwrap(), 2);
        assert_eq!(w.status(), WriteStatus::Pending);
        next_tx.send(()).unwrap();
        assert!(w.finish(Duration::from_secs(3)).is_err());
    }
    #[test]
    fn oversized_and_truncated() {
        let d = dir();
        let f = d.join("s.json");
        fs::write(&f, vec![32; LIMIT + 1]).unwrap();
        assert!(Session::load(&f).is_err());
        fs::write(&f, "{").unwrap();
        assert!(Session::load(&f).is_err());
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn clear_and_recovery_do_not_resurrect_history() {
        let d = dir();
        let f = d.join("session.json");
        let mut s = sess("https://open.org/");
        s.history = vec!["https://a.org/".into(), "https://b.org/".into()];
        s.bookmarks = vec!["https://keep.org/".into()];
        s.save(&f).unwrap();
        s.history = vec!["https://fresh.org/".into()];
        s.save(&f).unwrap();
        fs::write(&f, "{").unwrap();
        let restored = Session::load(&f).unwrap().0;
        assert!(restored.history.is_empty());
        assert_eq!(restored.bookmarks, s.bookmarks);
        assert_eq!(restored.tabs, s.tabs);
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn clear_from_existing_backup() {
        let d = dir();
        let f = d.join("session.json");
        let mut s = sess("https://open.org/");
        s.history = vec!["https://forget.org/".into()];
        s.bookmarks = vec!["https://memo.org/".into()];
        s.save(&f).unwrap();
        s.save(&f).unwrap();
        fs::write(&f, "{").unwrap();
        let (mut s, b) = Session::load(&f).unwrap();
        assert!(b);
        s.history.clear();
        s.save(&f).unwrap();
        fs::remove_file(&f).unwrap();
        let (r, b) = Session::load(&f).unwrap();
        assert!(b);
        assert!(r.history.is_empty());
        assert_eq!(r.bookmarks, s.bookmarks);
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn v2_to_v3_guide_must_be_native_issued() {
        let old=br#"{"version":2,"urls":["","data:text/html,lookalike","https://example.test/p?secret=test#top"],"pinned":[false,false,true],"active":2,"light":true,"office":true}"#;
        let mut s = Session::parse(old).unwrap();
        assert_eq!(s.version, 3);
        assert_eq!(s.active, 1);
        assert_eq!(s.appearance.theme, 1);
        assert!(s.office);
        assert!(!s.custom);
        assert_eq!(s.warm, 1);
        assert_eq!(
            s.tabs,
            [
                TabDescriptor::Home,
                TabDescriptor::from_live(false, "https://example.test/p")
            ]
        );
        s.tabs
            .push(TabDescriptor::from_live(true, "data:synthetic"));
        s.custom = true;
        s.warm = 3;
        s.appearance.layout = 1;
        s.appearance.width = 250;
        let path = dir();
        let f = path.join("s.json");
        s.save(&f).unwrap();
        let data = fs::read_to_string(&f).unwrap();
        for forbidden in ["data:", "secret", "top", "urls"] {
            assert!(!data.contains(forbidden));
        }
        let (r, _) = Session::load(&f).unwrap();
        assert_eq!(r, s.clean());
        let export = String::from_utf8(r.export_settings().unwrap()).unwrap();
        for forbidden in [
            "example",
            "history",
            "bookmarks",
            "tabs",
            "pinned",
            "getting_started",
        ] {
            assert!(!export.contains(forbidden));
        }
        fs::remove_dir_all(path).unwrap();
    }
    #[test]
    fn descriptor_confusion_and_unknown_formats_fail_closed() {
        for tab in [
            r#"{"kind":"guide","id":"https://example.test/"}"#,
            r#"{"kind":"guide","id":"getting_started","url":"data:x"}"#,
            r#"{"kind":"raw","url":"file:///x"}"#,
        ] {
            let s = format!(r#"{{"version":3,"tabs":[{tab}],"office":false}}"#);
            assert!(Session::parse(s.as_bytes()).is_err());
        }
        let s=Session::parse(br#"{"version":3,"tabs":[],"office":false,"warm":244,"custom":true,"appearance":{"width":65000,"layout":87,"density":99,"theme":255,"accent":47}}"#).unwrap();
        assert!(!s.custom);
        assert_eq!(s.warm, 1);
        assert_eq!(s.appearance, Appearance::default());
    }
    #[test]
    fn isolated_capacity_exhaustion_preserves_committed_snapshot() {
        let path = dir();
        let f = path.join("s.json");
        let s = sess("https://old.invalid/");
        s.save(&f).unwrap();
        let mut too_big = s.clone();
        too_big.history = vec!["https://example.test/".to_owned() + &"x".repeat(1200)];
        let before = fs::read(&f).unwrap();
        let mut remaining = before.len() + 16;
        let result = too_big.save_with(&f, |p, b| {
            remaining = remaining
                .checked_sub(b.len())
                .ok_or_else(|| io::Error::from(io::ErrorKind::StorageFull))?;
            replace_blob(p, b)
        });
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::StorageFull);
        assert_eq!(fs::read(&f).unwrap(), before);
        assert_eq!(Session::load(&f).unwrap(), (s.clean(), false));
        assert_eq!(
            Session::parse(&fs::read(f.with_extension("bak")).unwrap()).unwrap(),
            s.clean()
        );
        fs::remove_dir_all(path).unwrap();
    }
    #[test]
    fn shield_is_opt_in_and_does_not_export_site_data() {
        let v3 = br#"{"version":3,"tabs":[],"office":false}"#;
        let mut s = Session::parse(v3).unwrap();
        assert!(!s.shield_enabled);
        assert!(
            !Session::parse(br#"{"version":3,"tabs":[],"office":false,"shield_enabled":true}"#)
                .unwrap()
                .shield_enabled
        );
        assert_eq!(s.clean().version, 3);
        assert!(!String::from_utf8(serde_json::to_vec(&s.clean()).unwrap())
            .unwrap()
            .contains("shield"));
        s.shield_enabled = true;
        let upgraded = s.clean();
        assert_eq!(upgraded.version, 4);
        assert!(
            Session::parse(&serde_json::to_vec(&upgraded).unwrap())
                .unwrap()
                .shield_enabled
        );
        assert!(!String::from_utf8(s.export_settings().unwrap())
            .unwrap()
            .contains("shield"));
    }
    #[test]
    fn migration() {
        let s =
            Session::parse(br#"{"urls":["https://a.org/p?q=1","data:x"],"office":true}"#).unwrap();
        assert_eq!(
            s.tabs,
            [
                TabDescriptor::Home,
                TabDescriptor::from_live(false, "https://a.org/p")
            ]
        );
        assert_eq!(s.active, 0);
        assert!(s.office);
    }
    #[test]
    fn slow_writer_coalesces() {
        let (a, b) = mpsc::sync_channel(1);
        let (c, d) = mpsc::sync_channel(1);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let result = seen.clone();
        let mut w = Writer::spawn(move |s| {
            let mut o = result.lock().unwrap();
            if o.is_empty() {
                a.send(()).unwrap();
                d.recv().unwrap();
            }
            if let TabDescriptor::Web { url } = &s.tabs[1] {
                o.push(url.clone())
            } else {
                panic!("missing synthetic index")
            };
            Ok(())
        })
        .unwrap();
        w.submit(sess("first"));
        b.recv_timeout(Duration::from_secs(3)).unwrap();
        for i in 0..1000 {
            w.submit(sess(&i.to_string()))
        }
        c.send(()).unwrap();
        w.finish(Duration::from_secs(3)).unwrap();
        assert_eq!(*seen.lock().unwrap(), ["first", "999"]);
    }
    #[test]
    fn shutdown_reports_errors() {
        let mut w =
            Writer::spawn(|_| Err(io::Error::new(io::ErrorKind::PermissionDenied, "fixture")))
                .unwrap();
        w.submit(sess("x"));
        assert!(w.finish(Duration::from_secs(3)).is_err())
    }
    #[test]
    fn timeout_bounded() {
        let (a, b) = mpsc::sync_channel(1);
        let mut w = Writer::spawn(move |_| {
            let _ = b.recv_timeout(Duration::from_secs(4));
            Ok(())
        })
        .unwrap();
        w.submit(sess("x"));
        let err = w.finish(Duration::from_millis(1)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        let _ = a.send(());
    }
}
