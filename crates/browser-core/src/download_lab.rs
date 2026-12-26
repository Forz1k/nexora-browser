//! Local experimental policy for a future, independently qualified download adapter.
//!
//! Not reachable from the V0.5 application: DownloadStarting still cancels.
//! No filesystem path, OS command, network IO, executable launch, publication or
//! persisted authorization. A reported attachment check is not security evidence
//! until the external native adapter has its own independent validation.

use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

pub const MAX_PENDING: usize = 6;
pub const MAX_DOCUMENT: usize = 256 * 1024;
pub const MAX_RESERVED: usize = 512 * 1024;
pub const MAX_CHUNK: usize = 32 * 1024;
pub const CONSENT_WINDOW: Duration = Duration::from_secs(30);
pub const TRANSFER_WINDOW: Duration = Duration::from_secs(120);
pub const QUARANTINE_WINDOW: Duration = Duration::from_secs(60);

/// In-process native attachment identities. Not credentials or serializable IPC.
/// The UI/adapter must supply the actual current identity, not a requester claim.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Scope {
    pub profile: u64,
    pub controller: u64,
    pub navigation: u64,
}
impl Scope {
    fn valid(self) -> bool {
        self.profile != 0 && self.controller != 0 && self.navigation != 0
    }
}
/// Source attribution must already have been independently established by a trusted
/// native adapter. WebView2 top-level URL alone does NOT prove this attribution.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source {
    NativeUserInitiatedTopDocument,
    Unknown,
    FrameOrWorker,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    VerifiedHttps,
    Unknown,
}
pub struct Offer<'a> {
    pub scope: Scope,
    pub source: Source,
    pub transport: Transport,
    pub top_url: &'a str,
    pub request_url: &'a str,
    pub offered_filename: &'a str,
    pub declared_bytes: Option<u64>,
}

/// Copyable only within this process. No public constructor or deserializer.
/// A new Lab instance never accepts the previous instance's tickets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket {
    lab: u64,
    serial: u64,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rejection {
    Clock,
    IdentityExhausted,
    StaleTicket,
    UnknownContext,
    UnknownTransport,
    Origin,
    ScopeChanged,
    Filename,
    NameInUse,
    Length,
    Capacity,
    Allocation,
    WrongPhase,
    Sequence,
    Content,
    UnknownTrust,
    TrustDenied,
    TrustError,
    TrustChanged,
    AttachmentPathNotSupported,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    AwaitingConsent,
    Receiving,
    AwaitingTrust,
    CheckingTrust,
    /// The caller reported an acceptable attachment-service result for the
    /// immutable payload. Still held in memory; no release or filesystem API.
    QuarantinedReportedClean,
    Cancelled,
    Expired,
    Interrupted,
    Rejected(Rejection),
}
impl Phase {
    fn terminal(self) -> bool {
        matches!(
            self,
            Self::Cancelled | Self::Expired | Self::Interrupted | Self::Rejected(_)
        )
    }
}
pub struct ConsentPrompt<'a> {
    pub ticket: Ticket,
    pub origin: &'a str,
    /// Exact ephemeral source for native confirmation; never persisted or logged.
    pub source_url: &'a str,
    /// A restrictive display-only name, never passed to a filesystem.
    pub filename: &'a str,
    pub bytes: usize,
    pub expires_at: Instant,
}
/// Asynchronous validation should retain only this ticket and its own bounded
/// immutable staging object. This module never executes or writes the bytes.
pub struct Attachment<'a> {
    pub ticket: Ticket,
    pub source_url: &'a str,
    pub filename: &'a str,
    pub payload: &'a [u8],
}
/// Reported outcome of a trusted native attachment-service adapter, NOT an
/// attestation produced by this Rust module. All outcomes retain/deny quarantine;
/// no outcome authorizes a real file to be published.
pub enum TrustReport<'a> {
    Unavailable,
    Denied,
    Error,
    Changed,
    ReportedClean { rechecked_bytes: &'a [u8] },
}

struct Job {
    scope: Scope,
    origin: String,
    url: String,
    name: String,
    budget: usize,
    bytes: Vec<u8>,
    deadline: Instant,
    phase: Phase,
}

fn strict_https(raw: &str) -> Option<url::Url> {
    if raw.len() > 2048 || raw.trim() != raw || !raw.starts_with("https://") {
        return None;
    }
    let authority = raw["https://".len()..].split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let parsed = crate::checked(raw)?;
    // No retained query/fragment secrets. This first experiment is deliberately
    // narrower than real document portals and no redirects are authorized.
    if parsed.scheme() != "https" || parsed.query().is_some() || parsed.fragment().is_some() {
        return None;
    }
    Some(parsed)
}

/// No broad filename sanitizer/fallback. Refuse ambiguous names so the explicit
/// consent preview and the stated attachment are the same. No path separators,
/// multiple extensions, colon/ADS, whitespace, trailing dots/spaces, devices,
/// Unicode compatibility characters, or legacy DOS-short-name syntax.
pub fn is_supported_name(name: &str) -> bool {
    if !name.is_ascii() || name.len() > 48 || !name.ends_with(".txt") {
        return false;
    }
    let stem = &name[..name.len() - 4];
    if stem.is_empty()
        || !stem
            .bytes()
            .all(|n| n.is_ascii_alphanumeric() || matches!(n, b'_' | b'-'))
    {
        return false;
    }
    let upper = stem.to_ascii_uppercase();
    if matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return false;
    }
    for prefix in ["COM", "LPT"] {
        if let Some(tail) = upper.strip_prefix(prefix) {
            if !tail.is_empty() && tail.bytes().all(|c| c.is_ascii_digit()) {
                return false;
            }
        }
    }
    true
}

/// Content inspection, not MIME/extension trust. V0 supports deliberately
/// conservative UTF-8 office plain text: ordinary letters/digits/whitespace and
/// a small punctuation set. No archives/PDF/HTML, embedded control/format
/// characters, malformed UTF-8 or interpretation of active content. Non-office
/// Unicode, decomposed accents and unusual punctuation may be rejected. This
/// is not a malware classifier. Never auto-open or execute accepted text.
pub fn is_supported_text(payload: &[u8]) -> bool {
    if payload.is_empty() || payload.len() > MAX_DOCUMENT {
        return false;
    }
    let Ok(s) = std::str::from_utf8(payload) else {
        return false;
    };
    if !s
        .chars()
        .any(|c| c.is_ascii_alphanumeric() || matches!(c, 'А'..='я' | 'Ё' | 'ё'))
    {
        return false;
    }
    s.chars().all(|c| {
        c.is_ascii_alphanumeric()
            || matches!(
                c,
                'А'..='я'
                    | 'Ё'
                    | 'ё'
                    | ' '
                    | '\t'
                    | '\r'
                    | '\n'
                    | '.'
                    | ','
                    | ':'
                    | ';'
                    | '!'
                    | '?'
                    | '-'
                    | '_'
                    | '('
                    | ')'
                    | '\''
                    | '"'
                    | '/'
                    | '+'
                    | '='
                    | '%'
                    | '№'
                    | '«'
                    | '»'
                    | '–'
                    | '—'
            )
    }) && !s.lines().any(|line| line.starts_with("%PDF-"))
}

static NEXT_INSTANCE: AtomicU64 = AtomicU64::new(1);

/// All entries and opaque authorizations exist solely within this Lab.
/// No serialized state or restart restoration. Native adapter must use monotonic
/// Instant and report lifecycle invalidation before further events.
pub struct Lab {
    instance: u64,
    next: u64,
    last: Instant,
    failed_clock: bool,
    jobs: BTreeMap<u64, Job>,
}

impl Lab {
    pub fn new(now: Instant) -> Result<Self, Rejection> {
        let mut current = NEXT_INSTANCE.load(Ordering::Acquire);
        let instance = loop {
            let next = current.checked_add(1).ok_or(Rejection::IdentityExhausted)?;
            match NEXT_INSTANCE.compare_exchange_weak(
                current,
                next,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => break current,
                Err(observed) => current = observed,
            }
        };
        Ok(Self {
            instance,
            next: 1,
            last: now,
            failed_clock: false,
            jobs: BTreeMap::new(),
        })
    }
    fn invalidate(job: &mut Job, next: Phase) {
        job.bytes = Vec::new();
        job.url.clear();
        job.origin.clear();
        job.name.clear();
        job.budget = 0;
        job.phase = next;
    }
    pub fn expire(&mut self, now: Instant) -> Result<(), Rejection> {
        if self.failed_clock || now < self.last {
            self.failed_clock = true;
            for j in self.jobs.values_mut().filter(|j| !j.phase.terminal()) {
                Self::invalidate(j, Phase::Rejected(Rejection::Clock));
            }
            return Err(Rejection::Clock);
        }
        self.last = now;
        for j in self
            .jobs
            .values_mut()
            .filter(|j| !j.phase.terminal() && now >= j.deadline)
        {
            Self::invalidate(j, Phase::Expired);
        }
        Ok(())
    }
    fn owned(&mut self, t: Ticket, live: Scope, now: Instant) -> Result<&mut Job, Rejection> {
        self.expire(now)?;
        if t.lab != self.instance {
            return Err(Rejection::StaleTicket);
        }
        let j = self.jobs.get_mut(&t.serial).ok_or(Rejection::StaleTicket)?;
        if j.scope != live {
            if !j.phase.terminal() {
                Self::invalidate(j, Phase::Rejected(Rejection::ScopeChanged));
            }
            return Err(Rejection::ScopeChanged);
        }
        Ok(j)
    }
    pub fn status(&self, t: Ticket) -> Option<Phase> {
        if t.lab != self.instance {
            return None;
        }
        self.jobs.get(&t.serial).map(|j| j.phase)
    }
    pub fn pending(&self) -> usize {
        self.jobs.len()
    }
    pub fn reserved_bytes(&self) -> usize {
        self.jobs.values().map(|j| j.budget).sum()
    }
    /// Close all work for a controller/navigation/profile at scope invalidation.
    /// Caller must invoke on navigation, close, profile switch or origin change.
    pub fn invalidate_scope(&mut self, closed: Scope, now: Instant) -> Result<(), Rejection> {
        self.expire(now)?;
        for j in self
            .jobs
            .values_mut()
            .filter(|j| j.scope == closed && !j.phase.terminal())
        {
            Self::invalidate(j, Phase::Rejected(Rejection::ScopeChanged));
        }
        Ok(())
    }
    /// Accepted offers authorize NOTHING until the exact ticket receives a native
    /// user-confirmation event. HTTPS alone is not accepted as trust evidence.
    pub fn propose(&mut self, offer: Offer<'_>, now: Instant) -> Result<Ticket, Rejection> {
        self.expire(now)?;
        if !offer.scope.valid() || offer.source != Source::NativeUserInitiatedTopDocument {
            return Err(Rejection::UnknownContext);
        }
        if offer.transport != Transport::VerifiedHttps {
            return Err(Rejection::UnknownTransport);
        }
        let top = strict_https(offer.top_url).ok_or(Rejection::Origin)?;
        let url = strict_https(offer.request_url).ok_or(Rejection::Origin)?;
        if top.origin() != url.origin() {
            return Err(Rejection::Origin);
        }
        if !is_supported_name(offer.offered_filename) {
            return Err(Rejection::Filename);
        }
        let len = usize::try_from(offer.declared_bytes.ok_or(Rejection::Length)?)
            .map_err(|_| Rejection::Length)?;
        if len == 0 || len > MAX_DOCUMENT {
            return Err(Rejection::Length);
        }
        if self.jobs.len() >= MAX_PENDING || self.reserved_bytes() + len > MAX_RESERVED {
            return Err(Rejection::Capacity);
        }
        if self
            .jobs
            .values()
            .any(|x| !x.phase.terminal() && x.name.eq_ignore_ascii_case(offer.offered_filename))
        {
            return Err(Rejection::NameInUse);
        }
        let deadline = now.checked_add(CONSENT_WINDOW).ok_or(Rejection::Clock)?;
        let serial = self.next;
        self.next = self
            .next
            .checked_add(1)
            .ok_or(Rejection::IdentityExhausted)?;
        self.jobs.insert(
            serial,
            Job {
                scope: offer.scope,
                origin: top.origin().ascii_serialization(),
                url: url.into(),
                name: offer.offered_filename.into(),
                budget: len,
                bytes: Vec::new(),
                deadline,
                phase: Phase::AwaitingConsent,
            },
        );
        Ok(Ticket {
            lab: self.instance,
            serial,
        })
    }
    pub fn prompt(
        &mut self,
        t: Ticket,
        live: Scope,
        now: Instant,
    ) -> Result<ConsentPrompt<'_>, Rejection> {
        let j = self.owned(t, live, now)?;
        if j.phase != Phase::AwaitingConsent {
            return Err(Rejection::WrongPhase);
        }
        Ok(ConsentPrompt {
            ticket: t,
            origin: &j.origin,
            source_url: &j.url,
            filename: &j.name,
            bytes: j.budget,
            expires_at: j.deadline,
        })
    }
    /// This must only be invoked after affirmative NATIVE user consent to the displayed
    /// prompt; native adapter, not webpage script, determines that consent.
    /// Recheck live top origin and exact final source URL (canonical HTTPS).
    pub fn approve(
        &mut self,
        t: Ticket,
        live: Scope,
        top_url: &str,
        request_url: &str,
        now: Instant,
    ) -> Result<(), Rejection> {
        let j = self.owned(t, live, now)?;
        if j.phase != Phase::AwaitingConsent {
            return Err(Rejection::WrongPhase);
        }
        let agree = strict_https(top_url)
            .is_some_and(|u| u.origin().ascii_serialization() == j.origin)
            && strict_https(request_url).is_some_and(|u| u.as_str() == j.url);
        if !agree {
            Self::invalidate(j, Phase::Rejected(Rejection::Origin));
            return Err(Rejection::Origin);
        }
        if j.bytes.try_reserve_exact(j.budget).is_err() {
            Self::invalidate(j, Phase::Rejected(Rejection::Allocation));
            return Err(Rejection::Allocation);
        }
        let Some(deadline) = now.checked_add(TRANSFER_WINDOW) else {
            Self::invalidate(j, Phase::Rejected(Rejection::Clock));
            return Err(Rejection::Clock);
        };
        j.deadline = deadline;
        j.phase = Phase::Receiving;
        Ok(())
    }
    /// The adapter must supply the same exact source, and bytes read from the
    /// bound transfer. An offset replay, redirect/source change, unexplained
    /// progress reset or excess invalidates the entire job rather than resuming.
    pub fn append(
        &mut self,
        t: Ticket,
        live: Scope,
        request_url: &str,
        offset: usize,
        chunk: &[u8],
        now: Instant,
    ) -> Result<(), Rejection> {
        let j = self.owned(t, live, now)?;
        if j.phase != Phase::Receiving {
            return Err(Rejection::WrongPhase);
        }
        let source_ok = strict_https(request_url).is_some_and(|u| u.as_str() == j.url);
        let bad = if !source_ok {
            Some(Rejection::Origin)
        } else if offset != j.bytes.len() {
            Some(Rejection::Sequence)
        } else if chunk.is_empty()
            || chunk.len() > MAX_CHUNK
            || j.bytes.len() + chunk.len() > j.budget
        {
            Some(Rejection::Length)
        } else {
            None
        };
        if let Some(e) = bad {
            Self::invalidate(j, Phase::Rejected(e));
            return Err(e);
        }
        j.bytes.extend_from_slice(chunk);
        Ok(())
    }
    /// A native genuine terminal completion and actual byte count are adapter
    /// requirements; progress or HTTP status by itself must never call this.
    pub fn transfer_completed(
        &mut self,
        t: Ticket,
        live: Scope,
        request_url: &str,
        now: Instant,
    ) -> Result<(), Rejection> {
        let j = self.owned(t, live, now)?;
        if j.phase != Phase::Receiving {
            return Err(Rejection::WrongPhase);
        }
        let issue = if !strict_https(request_url).is_some_and(|u| u.as_str() == j.url) {
            Some(Rejection::Origin)
        } else if j.bytes.len() != j.budget {
            Some(Rejection::Length)
        } else if !is_supported_text(&j.bytes) {
            Some(Rejection::Content)
        } else {
            None
        };
        if let Some(e) = issue {
            Self::invalidate(j, Phase::Rejected(e));
            return Err(e);
        }
        let Some(deadline) = now.checked_add(QUARANTINE_WINDOW) else {
            Self::invalidate(j, Phase::Rejected(Rejection::Clock));
            return Err(Rejection::Clock);
        };
        j.deadline = deadline;
        j.phase = Phase::AwaitingTrust;
        Ok(())
    }
    /// No pathname or mutable file handle accepted. Real attachment trust awaits
    /// external adapter qualification. This method exposes only an immutable borrow.
    pub fn begin_attachment_check(
        &mut self,
        t: Ticket,
        live: Scope,
        now: Instant,
    ) -> Result<Attachment<'_>, Rejection> {
        let j = self.owned(t, live, now)?;
        if j.phase != Phase::AwaitingTrust {
            return Err(Rejection::WrongPhase);
        }
        j.phase = Phase::CheckingTrust;
        Ok(Attachment {
            ticket: t,
            source_url: &j.url,
            filename: &j.name,
            payload: &j.bytes,
        })
    }
    /// Only a report on this exact check, same unchanged bytes + live ticket,
    /// can move from CheckingTrust to still-quarantined reported-clean.
    pub fn attachment_report(
        &mut self,
        t: Ticket,
        live: Scope,
        report: TrustReport<'_>,
        now: Instant,
    ) -> Result<(), Rejection> {
        let j = self.owned(t, live, now)?;
        if j.phase != Phase::CheckingTrust {
            return Err(Rejection::WrongPhase);
        }
        let issue = match report {
            TrustReport::Unavailable => Some(Rejection::UnknownTrust),
            TrustReport::Denied => Some(Rejection::TrustDenied),
            TrustReport::Error => Some(Rejection::TrustError),
            TrustReport::Changed => Some(Rejection::TrustChanged),
            TrustReport::ReportedClean { rechecked_bytes } if rechecked_bytes != j.bytes => {
                Some(Rejection::TrustChanged)
            }
            TrustReport::ReportedClean { .. } => None,
        };
        if let Some(e) = issue {
            Self::invalidate(j, Phase::Rejected(e));
            return Err(e);
        }
        j.phase = Phase::QuarantinedReportedClean;
        Ok(())
    }
    pub fn cancel(&mut self, t: Ticket, live: Scope, now: Instant) -> Result<(), Rejection> {
        let j = self.owned(t, live, now)?;
        if !j.phase.terminal() {
            Self::invalidate(j, Phase::Cancelled);
        }
        Ok(())
    }
    pub fn interrupt(&mut self, t: Ticket, live: Scope, now: Instant) -> Result<(), Rejection> {
        let j = self.owned(t, live, now)?;
        if !j.phase.terminal() {
            Self::invalidate(j, Phase::Interrupted);
        }
        Ok(())
    }
    /// No destination path exists in V0. In particular NO overwrite, reparse-point,
    /// hard-link, UNC/device, ADS or race-prone path publication is possible through
    /// this kernel. Report all attempts to advance to file publication as unsupported.
    pub fn publish(&mut self, t: Ticket, live: Scope, now: Instant) -> Result<(), Rejection> {
        let j = self.owned(t, live, now)?;
        if j.phase == Phase::QuarantinedReportedClean {
            return Err(Rejection::AttachmentPathNotSupported);
        }
        Err(Rejection::WrongPhase)
    }
    /// Reap only terminal records using a ticket for this exact instance. No
    /// active byte state can be accessed or changed; even obsolete scopes can
    /// be reclaimed by the native owner after closing their controllers.
    pub fn reap(&mut self, t: Ticket, now: Instant) -> Result<(), Rejection> {
        self.expire(now)?;
        if t.lab != self.instance {
            return Err(Rejection::StaleTicket);
        }
        let j = self.jobs.get(&t.serial).ok_or(Rejection::StaleTicket)?;
        if !j.phase.terminal() {
            return Err(Rejection::WrongPhase);
        }
        self.jobs.remove(&t.serial);
        Ok(())
    }
}
