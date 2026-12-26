//! WebView2 policy for document-sourced HTTP(S) traffic. All live objects stay on the STA.
use browser_core::shield::{
    http_origin, Decision, OriginExceptions, RequestKind, ShieldCounts, ShieldIndex, ShieldMode,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use webview2_com::{
    ContentLoadingEventHandler, Microsoft::Web::WebView2::Win32::*,
    WebResourceRequestedEventHandler,
};
use windows::core::{w, Interface, Result, BOOL, PWSTR};
use windows::Win32::System::Com::CoTaskMemFree;

pub const TOGGLE: usize = 410;
pub const EXCEPT: usize = 411;
pub const SITE: usize = 412;
pub const ZOOM_IN: usize = 413;
pub const ZOOM_OUT: usize = 414;
pub const ZOOM_RESET: usize = 415;
pub const MANAGE: usize = 416;

pub struct Profile {
    pub mode: Cell<ShieldMode>,
    pub exceptions: RefCell<OriginExceptions>,
    pub counts: Cell<ShieldCounts>,
    fixture: bool,
    index: Cell<Option<&'static ShieldIndex>>,
    lab: Cell<Option<&'static ShieldIndex>>,
}

impl Profile {
    pub fn new(enabled: bool, qa: bool) -> Self {
        Self {
            mode: Cell::new(if enabled {
                ShieldMode::Basic
            } else {
                ShieldMode::Off
            }),
            exceptions: Default::default(),
            counts: Default::default(),
            fixture: qa,
            index: Cell::new(None),
            lab: Cell::new(None),
        }
    }
    // Called at controller creation or explicit mode change, NEVER from a request callback.
    pub fn prepare(&self) {
        if self.mode.get() == ShieldMode::Basic {
            self.index.set(Some(ShieldIndex::bundled()));
            if self.fixture {
                self.lab.set(Some(ShieldIndex::loopback_fixture()));
            }
        }
    }
    pub fn rule_info(&self) -> String {
        self.index.get().map_or_else(
            || "встроенный · не загружен".into(),
            |x| format!("v{} · {} правила · встроен", x.version(), x.rule_count()),
        )
    }
    fn record(&self, d: Decision, installed: bool) {
        let mut c = self.counts.get();
        c.record(d, installed);
        self.counts.set(c);
    }
    fn evaluate(&self, top: Option<&str>, target: &str, kind: RequestKind) -> Decision {
        if self.mode.get() == ShieldMode::Off {
            return Decision::Allow;
        }
        // Fixture rules match only localhost, and are selected only for an explicitly selected
        // synthetic guest with a committed numeric loopback top. Normal profiles never see them.
        let lab = self.lab.get().filter(|_| {
            top.is_some_and(|o| o == "http://127.0.0.1" || o.starts_with("http://127.0.0.1:"))
                && target.split_once("://").is_some_and(|(scheme, rest)| {
                    scheme == "http"
                        && rest.split(['/', '?', '#']).next().is_some_and(|a| {
                            a == "localhost"
                                || a.strip_prefix("localhost:").is_some_and(|p| {
                                    !p.is_empty() && p.bytes().all(|n| n.is_ascii_digit())
                                })
                        })
                })
        });
        lab.or(self.index.get()).map_or(Decision::Unsupported, |x| {
            x.evaluate(
                self.mode.get(),
                top,
                target,
                kind,
                &self.exceptions.borrow(),
            )
        })
    }
}

// A different controller gets a new binding. An orphaned callback cannot report effects for a new view.
#[derive(Default)]
pub struct Document {
    pub origin: RefCell<Option<String>>,
    pub closed: Cell<bool>,
    pub hooked: Cell<bool>,
}
impl Document {
    pub fn clear(&self) {
        self.origin.replace(None);
    }
}

/// Takes ownership of ONE COM-allocated UTF-16 string. Enforce the limit before allocating a Rust copy.
unsafe fn bounded_uri(p: PWSTR) -> Option<String> {
    if p.is_null() {
        return None;
    }
    let mut n = 0;
    while n <= 8192 && *p.0.add(n) != 0 {
        n += 1;
    }
    let s = (n <= 8192)
        .then(|| String::from_utf16(std::slice::from_raw_parts(p.0, n)).ok())
        .flatten();
    CoTaskMemFree(Some(p.0.cast()));
    s
}
pub unsafe fn install(
    web: &ICoreWebView2,
    env: &ICoreWebView2Environment,
    policy: Rc<Profile>,
    doc: Rc<Document>,
    nav: Rc<Cell<u64>>,
) -> Result<()> {
    policy.prepare();
    let mut token = 0;
    let committed = doc.clone();
    web.add_ContentLoading(
        &ContentLoadingEventHandler::create(Box::new(move |sender, args| {
            if let (Some(s), Some(a)) = (sender, args) {
                let mut id = 0;
                a.NavigationId(&mut id)?;
                if id == nav.get() && !committed.closed.get() {
                    committed.clear();
                    let mut error = BOOL(1);
                    a.IsErrorPage(&mut error)?;
                    if !error.as_bool() {
                        let mut p = PWSTR::null();
                        s.Source(&mut p)?;
                        committed
                            .origin
                            .replace(bounded_uri(p).and_then(|u| http_origin(&u)));
                    }
                }
            }
            Ok(())
        })),
        &mut token,
    )?;
    let v = web.cast::<ICoreWebView2_22>()?;
    for scheme in [w!("https://*"), w!("http://*")] {
        v.AddWebResourceRequestedFilterWithRequestSourceKinds(
            scheme,
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_DOCUMENT,
        )?;
    }
    let env = env.clone();
    web.add_WebResourceRequested(
        &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
            if doc.closed.get() {
                return Ok(());
            }
            let Some(a) = args else {
                policy.record(Decision::Unsupported, false);
                return Ok(());
            };
            if policy.mode.get() == ShieldMode::Off {
                policy.record(Decision::Allow, false);
                return Ok(());
            }
            let mut kind = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
            let decision = (|| {
                a.ResourceContext(&mut kind).ok()?;
                let k = match kind {
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => RequestKind::Document,
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => RequestKind::Script,
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => RequestKind::Image,
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH
                    | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST => RequestKind::Fetch,
                    _ => RequestKind::Other,
                };
                let mut p = PWSTR::null();
                a.Request().ok()?.Uri(&mut p).ok()?;
                let u = bounded_uri(p)?;
                Some(policy.evaluate(doc.origin.borrow().as_deref(), &u, k))
            })()
            .unwrap_or(Decision::Unsupported);
            let installed=matches!(decision,Decision::Block(_)) &&
            env.CreateWebResourceResponse(None,403,w!("Blocked by NEXORA Shield"),
            w!("Content-Length: 0\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff"))
                .and_then(|response| a.SetResponse(&response)).is_ok();
            policy.record(decision, installed);
            Ok(())
        })),
        &mut token,
    )?;
    Ok(())
}
