//! Local HTTP subresource policy. Never authorizes capabilities or writes a log.
//! The caller owns controller/epoch validation, profile selection and response installation.
//! Off is not a security exception: normal navigation, TLS and download policy still apply.
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

pub const MAX_RULE_BYTES: usize = 64 * 1024;
pub const MAX_RULES: usize = 256;
pub const MAX_EXCEPTIONS: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ShieldMode {
    #[default]
    Off,
    Basic,
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum RequestKind {
    Document,
    Script,
    Image,
    Fetch,
    Other,
    Unknown,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Block(u16),
    AllowException,
    Unsupported,
}

/// Records what actually happened, not how many rules matched. No identifying fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShieldCounts {
    pub allowed: u64,
    pub blocked: u64,
    pub excepted: u64,
    pub unsupported: u64,
    pub response_failed: u64,
}
impl ShieldCounts {
    pub fn record(&mut self, decision: Decision, response_installed: bool) {
        let n = match decision {
            Decision::Allow => &mut self.allowed,
            Decision::AllowException => &mut self.excepted,
            Decision::Unsupported => &mut self.unsupported,
            Decision::Block(_) if response_installed => &mut self.blocked,
            Decision::Block(_) => &mut self.response_failed,
        };
        *n = n.saturating_add(1);
    }
}

fn http_url(raw: &str) -> Option<url::Url> {
    // Reject nonabsolute and whitespace-normalized forms even if WHATWG can repair them.
    if raw.len() > 8192
        || raw.trim() != raw
        || !(raw
            .get(..7)
            .is_some_and(|s| s.eq_ignore_ascii_case("http://"))
            || raw
                .get(..8)
                .is_some_and(|s| s.eq_ignore_ascii_case("https://")))
    {
        return None;
    }
    let (_, after_scheme) = raw.split_once("://")?;
    let authority = after_scheme.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    crate::checked(raw)
}
/// Canonical ASCII scheme/host/effective port, without request data. IPv6 remains bracketed.
pub fn http_origin(raw: &str) -> Option<String> {
    Some(http_url(raw)?.origin().ascii_serialization())
}
fn exact_origin(raw: &str) -> Option<String> {
    if raw.len() > 1024 {
        return None;
    }
    let (scheme, tail) = raw.split_once("://")?;
    let authority = tail.strip_suffix('/').unwrap_or(tail);
    if scheme.is_empty()
        || authority.is_empty()
        || authority
            .bytes()
            .any(|b| matches!(b, b'/' | b'?' | b'#' | b'@'))
    {
        return None;
    }
    let origin = http_origin(raw)?;
    (origin.len() <= 300).then_some(origin)
}
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct OriginExceptions(BTreeSet<String>);
impl OriginExceptions {
    /// Native explicit consent only. Refuses a URL path rather than silently widening it.
    pub fn add(&mut self, origin: &str) -> bool {
        if self.0.len() >= MAX_EXCEPTIONS {
            return false;
        }
        exact_origin(origin).is_some_and(|s| self.0.insert(s))
    }
    pub fn remove(&mut self, origin: &str) -> bool {
        exact_origin(origin).is_some_and(|s| self.0.remove(&s))
    }
    pub fn contains(&self, origin: &str) -> bool {
        !self.0.is_empty() && exact_origin(origin).is_some_and(|s| self.0.contains(&s))
    }
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(String::as_str)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleError {
    Version,
    Size,
    Encoding,
    Lines,
    LineLength,
    Syntax,
    Host,
    Path,
    Duplicate,
    RuleCount,
    Empty,
}
#[derive(Default, Debug)]
struct Paths {
    any: Option<u16>,
    exact: BTreeMap<Box<str>, u16>,
}
#[derive(Debug)]
pub struct ShieldIndex {
    version: u32,
    count: usize,
    hosts: BTreeMap<Box<str>, BTreeMap<RequestKind, Paths>>,
}
fn valid_host(host: &str) -> bool {
    if host.is_empty()
        || host.len() > 253
        || !host.split('.').all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
    {
        return false;
    }
    // Require canonical WHATWG ASCII representation (including IPv4).
    url::Host::parse(host)
        .ok()
        .is_some_and(|h| h.to_string() == host)
}
fn valid_path(path: &str) -> bool {
    path == "*"
        || (path.len() <= 192
            && path.starts_with('/')
            && !path.contains("//")
            && !path.split('/').any(|part| matches!(part, "." | ".."))
            && path
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'/')))
}
impl ShieldIndex {
    /// Call once during explicit Basic-mode activation, never from a browser callback.
    pub fn bundled() -> &'static Self {
        static INDEX: OnceLock<ShieldIndex> = OnceLock::new();
        INDEX.get_or_init(|| {
            Self::compile(1, include_str!("shield_rules_v1.txt"))
                .expect("invalid bundled rule data")
        })
    }
    /// The caller must additionally restrict to a synthetic QA profile *and* a loopback top/target pair.
    /// Unlike bundled(), this index contains only harmless fixed loopback test endpoints.
    pub fn loopback_fixture() -> &'static Self {
        static INDEX: OnceLock<ShieldIndex> = OnceLock::new();
        INDEX.get_or_init(|| {
            Self::compile(1, "1 script localhost /ad.js\n2 fetch localhost /tracker")
                .expect("invalid loopback rules")
        })
    }
    /// Synchronous construction away from the interception callback. Errors return no partial list.
    /// No public remote list, code execution, regex, ABP importer or update mechanism.
    pub fn compile(version: u32, text: &str) -> Result<Self, RuleError> {
        if version == 0 {
            return Err(RuleError::Version);
        }
        if text.len() > MAX_RULE_BYTES {
            return Err(RuleError::Size);
        }
        if !text.is_ascii()
            || text
                .bytes()
                .any(|b| b.is_ascii_control() && !matches!(b, b'\n' | b'\t' | b'\r'))
        {
            return Err(RuleError::Encoding);
        }
        let mut index = Self {
            version,
            count: 0,
            hosts: BTreeMap::new(),
        };
        let mut ids = BTreeSet::new();
        for (i, line) in text.lines().enumerate() {
            if i >= 512 {
                return Err(RuleError::Lines);
            }
            if line.len() > 512 {
                return Err(RuleError::LineLength);
            }
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if index.count == MAX_RULES {
                return Err(RuleError::RuleCount);
            }
            let mut fields = line.split_ascii_whitespace();
            let id_token = fields.next().ok_or(RuleError::Syntax)?;
            let id = id_token
                .parse::<u16>()
                .ok()
                .filter(|n| *n != 0 && n.to_string() == id_token)
                .ok_or(RuleError::Syntax)?;
            let kind = match fields.next() {
                Some("script") => RequestKind::Script,
                Some("image") => RequestKind::Image,
                Some("fetch") => RequestKind::Fetch,
                _ => return Err(RuleError::Syntax),
            };
            let host = fields.next().ok_or(RuleError::Syntax)?;
            let path = fields.next().ok_or(RuleError::Syntax)?;
            if fields.next().is_some() {
                return Err(RuleError::Syntax);
            }
            if !valid_host(host) {
                return Err(RuleError::Host);
            }
            if !valid_path(path) {
                return Err(RuleError::Path);
            }
            if !ids.insert(id) {
                return Err(RuleError::Duplicate);
            }
            let paths = index
                .hosts
                .entry(host.into())
                .or_default()
                .entry(kind)
                .or_default();
            if paths.any.is_some() || (path == "*" && !paths.exact.is_empty()) {
                return Err(RuleError::Duplicate);
            }
            if path == "*" {
                paths.any = Some(id);
            } else if paths.exact.insert(path.into(), id).is_some() {
                return Err(RuleError::Duplicate);
            }
            index.count += 1;
        }
        if index.count == 0 {
            Err(RuleError::Empty)
        } else {
            Ok(index)
        }
    }
    pub fn version(&self) -> u32 {
        self.version
    }
    pub fn rule_count(&self) -> usize {
        self.count
    }
    /// Top is the CURRENT committed document of this controller, not an initiator guess.
    /// No first/third-party or frame-origin-dependent rules are implemented.
    pub fn evaluate(
        &self,
        mode: ShieldMode,
        top: Option<&str>,
        target: &str,
        kind: RequestKind,
        exceptions: &OriginExceptions,
    ) -> Decision {
        if mode == ShieldMode::Off {
            return Decision::Allow;
        }
        let Some(top) = top.and_then(http_url) else {
            return Decision::Unsupported;
        };
        let Some(target) = http_url(target) else {
            return Decision::Unsupported;
        };
        match kind {
            RequestKind::Document => return Decision::Allow,
            RequestKind::Other | RequestKind::Unknown => return Decision::Unsupported,
            _ => {}
        }
        if !exceptions.0.is_empty() && exceptions.0.contains(&top.origin().ascii_serialization()) {
            return Decision::AllowException;
        }
        let rule = target
            .host_str()
            .and_then(|host| self.hosts.get(host))
            .and_then(|kinds| kinds.get(&kind))
            .and_then(|paths| {
                paths
                    .any
                    .or_else(|| paths.exact.get(target.path()).copied())
            });
        rule.map_or(Decision::Allow, Decision::Block)
    }
}
