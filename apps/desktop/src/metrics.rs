//! Native Inspector: two bounded, on-demand samples off the STA. No paths, process
//! names, page content, COM objects or whole-machine working-set walks are retained.
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    mem::size_of,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{Diagnostics::ToolHelp::*, ProcessStatus::*, SystemInformation::*, Threading::*},
};

const MIB: u64 = 1024 * 1024;
static BUSY: AtomicBool = AtomicBool::new(false);
static GENERATION: AtomicU64 = AtomicU64::new(0);
static REPORT: Mutex<Option<String>> = Mutex::new(None);

unsafe fn physical() -> Option<MEMORYSTATUSEX> {
    let mut m = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    (GlobalMemoryStatusEx(&mut m) != 0).then_some(m)
}
pub unsafe fn available() -> Option<u64> {
    physical().map(|m| m.ullAvailPhys / MIB)
}
/// Total physical, available physical and **system-wide** commit headroom, MiB.
/// ullAvailPageFile is not used: its per-caller limit need not be the system limit.
pub unsafe fn memory() -> Option<(u64, u64, u64)> {
    let m = physical()?;
    let size = size_of::<PERFORMANCE_INFORMATION>() as u32;
    let mut perf = PERFORMANCE_INFORMATION {
        cb: size,
        ..Default::default()
    };
    if K32GetPerformanceInfo(&mut perf, size) == 0 {
        return None;
    }
    let free = perf
        .CommitLimit
        .checked_sub(perf.CommitTotal)?
        .checked_mul(perf.PageSize)?;
    Some((
        m.ullTotalPhys / MIB,
        m.ullAvailPhys / MIB,
        free as u64 / MIB,
    ))
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
fn ft(t: FILETIME) -> u64 {
    ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Identity {
    pid: u32,
    born: u64,
}
#[derive(Clone, Copy)]
struct Row {
    id: Identity,
    commit: Option<u64>,
    resident: Option<u64>,
    cpu: u64,
    io: Option<(u64, u64)>,
}
unsafe fn read_row(pid: u32) -> Option<Row> {
    // MINIMUM query access; do not enable privileges or open unrelated processes.
    let p = OpenProcess(
        PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
        0,
        pid,
    );
    if p.is_null() {
        return None;
    }
    let h = Handle(p);
    let (mut birth, mut exit, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // lpExitTime is undefined for a living process. A zero-time wait on this
    // exact handle proves liveness at observation (not a different reused PID).
    if WaitForSingleObject(h.0, 0) != WAIT_TIMEOUT
        || GetProcessTimes(h.0, &mut birth, &mut exit, &mut kernel, &mut user) == 0
    {
        return None;
    }
    let mut ex2 = PROCESS_MEMORY_COUNTERS_EX2 {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
        PrivateWorkingSetSize: usize::MAX,
        ..Default::default()
    };
    let size = ex2.cb;
    let (commit, resident) = if K32GetProcessMemoryInfo(
        h.0,
        (&mut ex2 as *mut PROCESS_MEMORY_COUNTERS_EX2).cast(),
        size,
    ) != 0
    {
        (
            Some(ex2.PrivateUsage as u64),
            (ex2.cb == size
                && ex2.PrivateWorkingSetSize > 0
                && ex2.PrivateWorkingSetSize != usize::MAX
                && ex2.PrivateWorkingSetSize <= ex2.WorkingSetSize)
                .then_some(ex2.PrivateWorkingSetSize as u64),
        )
    } else {
        let mut ex = PROCESS_MEMORY_COUNTERS_EX {
            cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        let size = ex.cb;
        (
            (K32GetProcessMemoryInfo(
                h.0,
                (&mut ex as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
                size,
            ) != 0)
                .then_some(ex.PrivateUsage as u64),
            None,
        )
    };
    let mut io = IO_COUNTERS::default();
    let io = (GetProcessIoCounters(h.0, &mut io) != 0)
        .then_some((io.ReadTransferCount, io.WriteTransferCount));
    // Refuse a row if it exited during the several observations.
    if WaitForSingleObject(h.0, 0) != WAIT_TIMEOUT {
        return None;
    }
    Some(Row {
        id: Identity {
            pid,
            born: ft(birth),
        },
        commit,
        resident,
        cpu: ft(kernel) + ft(user),
        io,
    })
}
struct Sample {
    at: Instant,
    root: u32,
    rows: BTreeMap<u32, Row>,
    missing: usize,
    captured_utc: SYSTEMTIME,
}
fn cancelled(ticket: Option<u64>) -> bool {
    ticket.is_some_and(|t| GENERATION.load(Ordering::Acquire) != t)
}
unsafe fn collect(ticket: Option<u64>) -> Option<Sample> {
    if cancelled(ticket) {
        return None;
    }
    // A pid from this Toolhelp snapshot must not be a new process created after
    // the snapshot. A reused parent also cannot have been born after its child.
    let mut before = FILETIME::default();
    GetSystemTimePreciseAsFileTime(&mut before);
    let cutoff = ft(before);
    let s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if s == INVALID_HANDLE_VALUE {
        return None;
    }
    let s = Handle(s);
    let mut p = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    if Process32FirstW(s.0, &mut p) == 0 {
        return None;
    }
    let mut children = BTreeMap::<u32, Vec<u32>>::new();
    let mut scanned = 0usize;
    loop {
        scanned += 1;
        if scanned > 16_384 || cancelled(ticket) {
            return None;
        }
        if p.th32ProcessID != p.th32ParentProcessID {
            children
                .entry(p.th32ParentProcessID)
                .or_default()
                .push(p.th32ProcessID);
        }
        if Process32NextW(s.0, &mut p) == 0 {
            if GetLastError() != ERROR_NO_MORE_FILES {
                return None;
            }
            break;
        }
    }
    drop(s);
    let root = GetCurrentProcessId();
    let r = read_row(root)?;
    let mut rows = BTreeMap::from([(root, r)]);
    let mut queue = VecDeque::from([root]);
    let mut seen = BTreeSet::from([root]);
    let mut missing = 0;
    while let Some(parent) = queue.pop_front() {
        if cancelled(ticket) {
            return None;
        }
        let parent_birth = rows.get(&parent).map(|p| p.id.born);
        for &pid in children.get(&parent).into_iter().flatten() {
            if cancelled(ticket) {
                return None;
            }
            if !seen.insert(pid) {
                continue;
            }
            // Cap per-sample handle opens independently of number of system processes.
            let row = (seen.len() <= 1024 && parent_birth.is_some())
                .then(|| read_row(pid))
                .flatten();
            if let Some(child) =
                row.filter(|r| r.id.born <= cutoff && parent_birth.is_some_and(|p| r.id.born >= p))
            {
                rows.insert(pid, child);
            } else {
                missing += 1;
            }
            queue.push_back(pid);
        }
    }
    let mut captured_utc = SYSTEMTIME::default();
    GetSystemTime(&mut captured_utc);
    Some(Sample {
        at: Instant::now(),
        root,
        rows,
        missing,
        captured_utc,
    })
}
type NormalizedRates = (f64, Option<(f64, f64)>);
fn rates(a: &Sample, b: &Sample, cpus: u32) -> Option<NormalizedRates> {
    if cpus == 0 || a.missing != 0 || b.missing != 0 || a.rows.len() != b.rows.len() {
        return None;
    }
    let secs = b.at.checked_duration_since(a.at)?.as_secs_f64();
    if secs <= 0.0 {
        return None;
    }
    let mut cpu = 0u64;
    let mut io = Some((0u64, 0u64));
    for (pid, r) in &b.rows {
        let l = a.rows.get(pid)?;
        if l.id != r.id {
            return None;
        }
        cpu = cpu.checked_add(r.cpu.checked_sub(l.cpu)?)?;
        io = io.and_then(|(read, write)| {
            let (rd, wd) = r.io?;
            let (rs, ws) = l.io?;
            Some((
                read.checked_add(rd.checked_sub(rs)?)?,
                write.checked_add(wd.checked_sub(ws)?)?,
            ))
        });
    }
    Some((
        cpu as f64 / 10_000_000.0 / secs * 100.0 / cpus as f64,
        io.map(|(r, w)| (r as f64 / 1024. / secs, w as f64 / 1024. / secs)),
    ))
}
fn amount(s: &Sample, field: fn(&Row) -> Option<u64>) -> String {
    let (n, bytes) = s
        .rows
        .values()
        .filter_map(field)
        .fold((0usize, 0u64), |(n, b), v| (n + 1, b.saturating_add(v)));
    if n == 0 {
        return "UNAVAILABLE".into();
    }
    format!(
        "{:.1} МиБ ({n}/{})",
        bytes as f64 / MIB as f64,
        s.rows.len() + s.missing
    )
}
fn format_sample(a: &Sample, b: &Sample, cpus: u32, sdk: Option<Vec<u32>>) -> String {
    let rate = rates(a, b, cpus);
    let cpu = rate
        .map(|(c, _)| format!("{c:.2}%"))
        .unwrap_or_else(|| "UNAVAILABLE".into());
    let io = rate
        .and_then(|(_, io)| io)
        .map(|(r, w)| format!("{r:.1}/{w:.1} КиБ/с"))
        .unwrap_or_else(|| "UNAVAILABLE".into());
    let sdk = sdk
        .map(|ids| {
            let ids: BTreeSet<_> = ids.into_iter().collect();
            let outside = ids.iter().filter(|p| !b.rows.contains_key(p)).count();
            format!(
                "{} заявлено; {outside} вне подтверждённого дерева",
                ids.len()
            )
        })
        .unwrap_or_else(|| "UNAVAILABLE".into());
    let shell = b
        .rows
        .get(&b.root)
        .and_then(|r| r.commit)
        .map(|v| format!("{:.1} МиБ", v as f64 / MIB as f64))
        .unwrap_or_else(|| "UNAVAILABLE".into());
    let t = b.captured_utc;
    format!("Снимок UTC: {:04}-{:02}-{:02} {:02}:{:02}:{:02}.\nДерево NEXORA: {} подтверждено, {} недоступно.\nЧастная резидентная память: {}\nPrivate commit: {} (оболочка: {shell})\nCPU по всем логическим ядрам: {cpu}; I/O чтение/запись (не только диск): {io}.\nПроцессы профиля (SDK, отдельно): {sdk}.\nОбщие и отделённые процессы не распределяются по вкладкам;\nGPU, hard faults и память отдельных вкладок: UNAVAILABLE.",
        t.wYear,t.wMonth,t.wDay,t.wHour,t.wMinute,t.wSecond,b.rows.len(),b.missing,amount(b,|r|r.resident),amount(b,|r|r.commit))
}
/// Call only on opening an Inspector, or its visible-only refresh (>=1 s).
/// The optional SDK PID list was captured on the STA; no COM objects cross threads.
/// It is coverage evidence only. SDK-only or shared processes are not added to totals.
pub fn request(sdk: Option<Vec<u32>>, ready: impl FnOnce() + Send + 'static) -> bool {
    if BUSY
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed)
        .is_err()
    {
        return false;
    }
    let ticket = {
        let mut report = REPORT.lock().unwrap_or_else(|e| e.into_inner());
        *report = None;
        GENERATION.fetch_add(1, Ordering::AcqRel).wrapping_add(1)
    };
    let spawn = std::thread::Builder::new()
        .name("inspector-sample".into())
        .spawn(move || {
            struct BusyGuard;
            impl Drop for BusyGuard {
                fn drop(&mut self) {
                    BUSY.store(false, Ordering::Release);
                }
            }
            let busy = BusyGuard;
            let report = unsafe {
                collect(Some(ticket)).and_then(|first| {
                    let until = Instant::now() + Duration::from_secs(1);
                    while Instant::now() < until {
                        if cancelled(Some(ticket)) {
                            return None;
                        }
                        std::thread::sleep(
                            Duration::from_millis(25)
                                .min(until.saturating_duration_since(Instant::now())),
                        );
                    }
                    let second = collect(Some(ticket))?;
                    Some(format_sample(
                        &first,
                        &second,
                        GetActiveProcessorCount(u16::MAX),
                        sdk,
                    ))
                })
            }
            .unwrap_or_else(|| "Данные недоступны (UNAVAILABLE)".into());
            // Cancellation and publication share the same short lock. No COM
            // object or OS scan is held under it.
            {
                let mut slot = REPORT.lock().unwrap_or_else(|e| e.into_inner());
                if cancelled(Some(ticket)) {
                    return;
                }
                *slot = Some(report);
            }
            drop(busy);
            if !cancelled(Some(ticket)) {
                ready();
            }
        });
    if spawn.is_err() {
        BUSY.store(false, Ordering::Release);
        return false;
    }
    true
}
/// Invalidates any outstanding worker and cached result; the worker exits at
/// the next bounded checkpoint. The UI also checks its own request generation.
pub fn cancel() {
    let mut report = REPORT.lock().unwrap_or_else(|e| e.into_inner());
    GENERATION.fetch_add(1, Ordering::AcqRel);
    *report = None;
}
pub fn snapshot() -> String {
    REPORT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_else(|| "Измерение ещё не выполнено".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(at: Instant, pid: u32, born: u64, cpu: u64) -> Sample {
        let row = Row {
            id: Identity { pid, born },
            commit: Some(2 * MIB),
            resident: None,
            cpu,
            io: Some((5120, 2048)),
        };
        Sample {
            at,
            root: pid,
            rows: BTreeMap::from([(pid, row)]),
            missing: 0,
            captured_utc: SYSTEMTIME::default(),
        }
    }
    #[test]
    fn churn_or_incomplete_delta_is_unavailable() {
        let now = Instant::now();
        let a = sample(now, 7, 10, 1);
        let mut b = sample(now + Duration::from_secs(1), 7, 11, 101);
        assert!(rates(&a, &b, 2).is_none());
        b.rows.get_mut(&7).unwrap().id.born = 10;
        b.missing = 1;
        assert!(rates(&a, &b, 2).is_none());
    }
    #[test]
    fn cpu_normalizes_and_unsupported_is_not_zero() {
        let now = Instant::now();
        let a = sample(now, 7, 10, 0);
        let mut b = sample(now + Duration::from_secs(1), 7, 10, 10_000_000);
        assert_eq!(rates(&a, &b, 4).unwrap().0, 25.0);
        b.rows.get_mut(&7).unwrap().io = None;
        assert!(rates(&a, &b, 4).unwrap().1.is_none());
        assert_eq!(amount(&b, |r| r.resident), "UNAVAILABLE");
        assert!(format_sample(&a, &b, 4, Some(vec![7, 7, 8])).contains("2 заявлено; 1 вне"));
    }
    #[test]
    fn cancelled_request_never_publishes_or_calls_ready() {
        let (tx, rx) = std::sync::mpsc::channel();
        assert!(request(None, move || {
            let _ = tx.send(());
        }));
        cancel();
        let limit = Instant::now() + Duration::from_secs(3);
        while BUSY.load(Ordering::Acquire) && Instant::now() < limit {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!BUSY.load(Ordering::Acquire));
        assert!(rx.try_recv().is_err());
        assert_eq!(snapshot(), "Измерение ещё не выполнено");
    }
    #[test]
    fn real_host_snapshot_includes_own_birth_identity() {
        unsafe {
            let s = collect(None).expect("Toolhelp enumeration failed");
            let r = &s.rows[&GetCurrentProcessId()];
            assert!(r.id.born > 0 && r.commit.is_some_and(|v| v > 0));
            assert!(memory().is_some_and(|(total, avail, _)| total > 0 && avail <= total));
        }
    }
}
