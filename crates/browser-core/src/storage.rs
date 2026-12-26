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
#[derive(Default, Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Session {
    #[serde(default)]
    pub version: u8,
    pub urls: Vec<String>,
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
}
fn bad() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid snapshot")
}
fn clean_list(v: &[String], limit: usize) -> Vec<String> {
    v.iter().filter_map(|u| location(u)).take(limit).collect()
}
impl Session {
    pub fn clean(&self) -> Self {
        let mut urls = Vec::new();
        let mut pins = Vec::new();
        let mut active = 0;
        for (i, u) in self.urls.iter().take(MAX_TABS).enumerate() {
            if let Some(clean) = if u.is_empty() {
                Some(String::new())
            } else {
                location(u)
            } {
                if i <= self.active {
                    active = urls.len();
                }
                urls.push(clean);
                pins.push(self.pinned.get(i).copied().unwrap_or(false));
            }
        }
        Self {
            version: 2,
            urls,
            office: self.office,
            active,
            pinned: pins,
            history: clean_list(&self.history, 100),
            bookmarks: clean_list(&self.bookmarks, 100),
            search: self.search.min(2),
            light: self.light,
        }
    }
    fn parse(bytes: &[u8]) -> io::Result<Self> {
        let v: serde_json::Value = serde_json::from_slice(bytes)?;
        let version = v.get("version").and_then(|v| v.as_u64()).unwrap_or(1);
        if version > 2 {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "newer session version",
            ));
        }
        let mut s: Self = serde_json::from_value(v)?;
        if s.urls.len() > MAX_TABS
            || s.history.len() > 100
            || s.bookmarks.len() > 100
            || s.pinned.len() > MAX_TABS
        {
            return Err(bad());
        }
        if version == 1 {
            s.urls.truncate(MAX_TABS - 1);
            s.urls.insert(0, String::new());
            s.active = 0;
            s.pinned.clear()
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
            urls: vec!["".into(), u.into()],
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
        assert_eq!(restored.urls, s.urls);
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
    fn migration() {
        let s =
            Session::parse(br#"{"urls":["https://a.org/p?q=1","data:x"],"office":true}"#).unwrap();
        assert_eq!(s.urls, ["", "https://a.org/p"]);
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
            o.push(s.urls[1].clone());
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
