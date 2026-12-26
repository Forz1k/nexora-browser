//! Isolated, single-thread benchmark only; the counting allocator is NOT linked into NEXORA.
use browser_core::shield::{Decision, OriginExceptions, RequestKind, ShieldIndex, ShieldMode};
use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

struct Count;
static LIVE: AtomicUsize = AtomicUsize::new(0);
#[global_allocator]
static ALLOC: Count = Count;
// SAFETY: sole delegate is System with the original pointer and layout. Counters do not allocate.
// GlobalAlloc's default realloc/alloc_zeroed go through these same two methods.
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            LIVE.fetch_add(layout.size(), Ordering::Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.dealloc(ptr, layout) };
    }
}
const TEXT: &str = include_str!("../src/shield_rules_v1.txt");

fn percentiles(ns: &[u64]) -> serde_json::Value {
    let mut time = ns.to_vec();
    time.sort_unstable();
    let at = |p: usize| time[(p * time.len()).div_ceil(100) - 1];
    serde_json::json!({"n":ns.len(), "p50_ns":at(50),"p95_ns":at(95),"p99_ns":at(99),"max_ns":time[time.len()-1]})
}
fn main() {
    // Predeclare workload and sample count; do not time console output or serialization.
    const CYCLES: usize = 6000;
    let top = Some("https://office.example");
    let requests = [
        (
            "https://mc.yandex.ru/metrika/tag.js?fixture=1",
            RequestKind::Script,
            Decision::Block(4),
        ),
        (
            "https://office.example/styles/app.css",
            RequestKind::Other,
            Decision::Unsupported,
        ),
        (
            "https://office.example/notes",
            RequestKind::Document,
            Decision::Allow,
        ),
        (
            "https://region1.google-analytics.com/mp/collect",
            RequestKind::Fetch,
            Decision::Block(3),
        ),
        (
            "https://assets.office.example/icons/scale.svg",
            RequestKind::Image,
            Decision::Allow,
        ),
        (
            "https://assets.office.example/runtime.js",
            RequestKind::Script,
            Decision::Allow,
        ),
    ];
    let _warm = ShieldIndex::bundled();
    // Warm process-wide URL initialization before isolating this second copy of the index.
    let before = LIVE.load(Ordering::Relaxed);
    let idx = ShieldIndex::compile(1, TEXT).unwrap();
    let heap = LIVE.load(Ordering::Relaxed).checked_sub(before).unwrap();
    let ex = OriginExceptions::default();
    let mut parse = Vec::with_capacity(500);
    for _ in 0..500 {
        let s = Instant::now();
        let other = black_box(ShieldIndex::compile(1, black_box(TEXT)).unwrap());
        parse.push(s.elapsed().as_nanos() as u64);
        drop(other);
    }
    for i in 0..300 {
        let (url, kind, expect) = requests[i % requests.len()];
        assert_eq!(idx.evaluate(ShieldMode::Basic, top, url, kind, &ex), expect);
    }
    let mut decision = Vec::with_capacity(CYCLES);
    for i in 0..CYCLES {
        let (url, kind, expect) = requests[i % requests.len()];
        let s = Instant::now();
        let d =
            black_box(idx.evaluate(ShieldMode::Basic, black_box(top), black_box(url), kind, &ex));
        decision.push(s.elapsed().as_nanos() as u64);
        assert_eq!(d, expect);
    }
    println!(
        "{}",
        serde_json::json!({"scope":"isolated Rust decision path; counting allocator; no callback, IO or WebView",
        "target_os":std::env::consts::OS,"arch":std::env::consts::ARCH,"rules":idx.rule_count(),
        "input_bytes":TEXT.len(),"index_heap_requested_bytes":heap,"index_inline_bytes":std::mem::size_of_val(&idx),
        "index_size_note":"live Rust allocation payload after compile; excludes allocator metadata, fragmentation, code and shared tables; NOT RSS or private commit",
        "parse":percentiles(&parse),"decision":percentiles(&decision),"parse_ns":parse,"decision_ns":decision})
    );
}
