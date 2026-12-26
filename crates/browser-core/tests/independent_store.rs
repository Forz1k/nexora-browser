use browser_core::{Session, TabDescriptor};
use std::{fs, path::PathBuf};
fn dir(suffix: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "nexora-independent-store-{}-{suffix}",
        std::process::id()
    ));
    fs::create_dir(&dir).unwrap();
    dir
}
fn sample() -> Session {
    Session {
        version: 3,
        active: 1,
        tabs: vec![
            TabDescriptor::Home,
            TabDescriptor::Web {
                url: "https://example.test/work?cap=x#note".into(),
            },
        ],
        pinned: vec![false, true],
        history: vec!["https://example.test/forget".into()],
        bookmarks: vec!["https://example.test/bmark".into()],
        ..Session::default()
    }
}
#[test]
fn direct_clear_and_fallback_cannot_resurrect() {
    let d = dir("direct");
    let p = d.join("session.json");
    let mut s = sample();
    s.save(&p).unwrap();
    s.history.clear();
    s.save(&p).unwrap();
    fs::write(&p, "{").unwrap();
    let (a, bak) = Session::load(&p).unwrap();
    fs::remove_dir_all(d).unwrap();
    assert!(bak);
    assert!(a.history.is_empty());
    assert_eq!(a.pinned, vec![false, true]);
    assert_eq!(
        a.tabs[1],
        TabDescriptor::Web {
            url: "https://example.test/work".into()
        }
    );
    assert_eq!(a.bookmarks.len(), 1);
}
#[test]
fn recovering_clear_and_fallback_cannot_resurrect() {
    let d = dir("recovered");
    let p = d.join("session.json");
    let s = sample();
    s.save(&p).unwrap();
    s.save(&p).unwrap();
    fs::write(&p, "{").unwrap();
    let (mut loaded, bak) = Session::load(&p).unwrap();
    assert!(bak);
    loaded.history.clear();
    loaded.save(&p).unwrap();
    fs::write(&p, "{").unwrap();
    let (a, bak) = Session::load(&p).unwrap();
    fs::remove_dir_all(d).unwrap();
    assert!(bak);
    assert!(a.history.is_empty(), "forgotten records restored");
    assert_eq!(a.pinned, vec![false, true]);
    assert_eq!(a.bookmarks.len(), 1);
}
#[test]
fn maximum_crud_budget_and_lazy_fields() {
    let d = dir("max");
    let p = d.join("session.json");
    let mut s = sample();
    let urls: Vec<String> = (0..100)
        .map(|id| format!("https://example.test/{id}/{}", "x".repeat(8140)))
        .collect();
    s.history = urls.clone();
    s.bookmarks = urls.clone();
    s.tabs = urls
        .into_iter()
        .map(|url| TabDescriptor::Web { url })
        .collect();
    s.active = 99;
    s.pinned = (0..100).map(|i| i == 99).collect();
    s.save(&p).unwrap();
    let (a, bak) = Session::load(&p).unwrap();
    fs::remove_dir_all(d).unwrap();
    assert!(!bak);
    assert_eq!(a.active, 99);
    assert_eq!(a.pinned, s.pinned);
    assert_eq!(a.history, s.history);
    assert_eq!(a.bookmarks, s.bookmarks);
}
