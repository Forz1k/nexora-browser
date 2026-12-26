//! Compiled ONLY into the Rust test harness. No environment variable or switch in the
//! distributable executable can select this path. Hold one genuine SDK completion;
//! WebView2 itself is untouched. Its exact original key, result and COM object survive.
use super::{Event, QUEUE};
use std::cell::RefCell;
use std::time::{Duration, Instant};
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Sleep,
    Env,
    View,
}
#[derive(Default)]
struct Gate {
    kind: Option<Kind>,
    held: Option<(Instant, Event)>,
}
thread_local! {static GATE:RefCell<Gate>=RefCell::new(Gate::default());}
pub fn enable() -> bool {
    let kind = match std::env::var("NEXORA_TEST_CALLBACK").as_deref() {
        Ok("sleep") => Kind::Sleep,
        Ok("env") => Kind::Env,
        Ok("view") => Kind::View,
        _ => return false,
    };
    GATE.with_borrow_mut(|g| g.kind = Some(kind));
    true
}
pub fn filter(e: Event) -> Option<Event> {
    GATE.with_borrow_mut(|g| {
        let k = match &e {
            Event::Slept(_, _, true) => Some(Kind::Sleep),
            Event::Environment(_, Some(_)) => Some(Kind::Env),
            Event::Ready(_, Some(_)) => Some(Kind::View),
            _ => None,
        };
        if let Some(k) = k {
            if g.kind == Some(k) {
                g.kind = None;
                g.held = Some((
                    Instant::now() + Duration::from_secs(if k == Kind::Sleep { 16 } else { 34 }),
                    e,
                ));
                eprintln!("QA_HELD_REAL_COMPLETION");
                return None;
            }
        }
        if matches!(e, Event::Tick(2))
            && g.held
                .as_ref()
                .is_some_and(|(due, _)| Instant::now() >= *due)
        {
            let (_, delayed) = g.held.take().unwrap();
            QUEUE.with_borrow_mut(|q| q.push_back(delayed));
            eprintln!("QA_RELEASED_ORIGINAL_COMPLETION");
        }
        Some(e)
    })
}
