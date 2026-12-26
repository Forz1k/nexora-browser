//! Isolated Windows QA example; never linked to the desktop binary. Only a fixed document
//! and two srcdoc frames. Native observers count events, do not interpret commands.
use std::{
    cell::{Cell, RefCell},
    error::Error,
    fs,
    path::Path,
    ptr::{null, null_mut},
    rc::Rc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    core::{Interface, BOOL, HSTRING, PCWSTR, PWSTR},
    Win32::{
        Foundation::HWND,
        System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED},
    },
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
type Outcome<T> = std::result::Result<T, Box<dyn Error>>;

// The standard (non-native) frame postMessage is an independent liveness signal in both modes.
// The host does not expose a privileged object even for positive controls.
const HTML: &str = r#"<!doctype html><meta charset=utf-8><title>starting</title>
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline'; frame-src about:">
<script>
addEventListener('DOMContentLoaded',()=>{
  let done=new Set(), own=false, frames=new Map();
  function update(){if(own&&done.size===2)document.title='all-attempted';}
  addEventListener('message',e=>{
    if(frames.get(e.source)===e.data){done.add(e.data);update();}
  });
  for (const id of ['same','opaque']){
    const el=document.createElement('iframe');
    if(id==='opaque')el.setAttribute('sandbox','allow-scripts');
    el.srcdoc='<script>try{chrome.webview.postMessage("'+id+'")}catch(e){}parent.postMessage("'+id+'","*")<\/script>';
    document.body.append(el);frames.set(el.contentWindow,id);
  }
  try{chrome.webview.postMessage('top')}catch(e){}
  own=true;update();
});
</script><body></body>"#;

unsafe fn poll() {
    let mut m = MSG::default();
    for _ in 0..128 {
        if PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) == 0 {
            break;
        }
        TranslateMessage(&m);
        DispatchMessageW(&m);
    }
    std::thread::sleep(Duration::from_millis(5));
}
unsafe fn wait(f: impl Fn() -> bool, secs: u64) -> Outcome<()> {
    let deadline = Instant::now() + Duration::from_secs(secs);
    while !f() {
        if Instant::now() >= deadline {
            return Err("WebView2 QA signal timed out".into());
        }
        poll();
    }
    Ok(())
}
#[derive(Default)]
struct Counts {
    top: Cell<u32>,
    same: Cell<u32>,
    opaque: Cell<u32>,
    hooks: Cell<u32>,
    unexpected: Cell<u32>,
    finished: Cell<bool>,
}
fn bump(x: &Cell<u32>) {
    x.set(x.get().saturating_add(1));
}
unsafe fn note(c: &Counts, top: bool, a: Option<ICoreWebView2WebMessageReceivedEventArgs>) {
    let mut value = PWSTR::null();
    if let Some(args) = a {
        if args.TryGetWebMessageAsString(&mut value).is_ok() {
            match (top, take_pwstr(value).as_str()) {
                (true, "top") => bump(&c.top),
                (false, "same") => bump(&c.same),
                (false, "opaque") => bump(&c.opaque),
                _ => bump(&c.unexpected),
            }
            return;
        }
    }
    bump(&c.unexpected);
}
unsafe fn trial(env: &ICoreWebView2Environment, hwnd: HWND, enabled: bool) -> Outcome<bool> {
    let slot = Rc::new(RefCell::new(None));
    let out = slot.clone();
    env.CreateCoreWebView2Controller(
        hwnd,
        &CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |r, ctrl| {
            *out.borrow_mut() =
                Some(r.and_then(|_| ctrl.ok_or(windows::Win32::Foundation::E_POINTER.into())));
            Ok(())
        })),
    )?;
    wait(|| slot.borrow().is_some(), 25)?;
    let ctrl = slot.borrow_mut().take().ok_or("no controller")??;
    let web = ctrl.CoreWebView2()?;
    let settings = web.Settings()?;
    settings.SetAreHostObjectsAllowed(false)?;
    settings.SetIsWebMessageEnabled(enabled)?;
    let mut objects = BOOL(1);
    let mut messages = BOOL::default();
    settings.AreHostObjectsAllowed(&mut objects)?;
    settings.IsWebMessageEnabled(&mut messages)?;
    if objects.as_bool() || messages.as_bool() != enabled {
        return Err("settings readback mismatch".into());
    }
    let counts = Rc::new(Counts::default());
    let mut token = 0;
    let c = counts.clone();
    web.add_WebMessageReceived(
        &WebMessageReceivedEventHandler::create(Box::new(move |_, a| {
            note(&c, true, a);
            Ok(())
        })),
        &mut token,
    )?;
    let c = counts.clone();
    web.cast::<ICoreWebView2_4>()?.add_FrameCreated(
        &FrameCreatedEventHandler::create(Box::new(move |_, a| {
            let c2 = c.clone();
            let f = a
                .ok_or(windows::Win32::Foundation::E_POINTER)?
                .Frame()?
                .cast::<ICoreWebView2Frame2>()?;
            let mut frame_token = 0;
            f.add_WebMessageReceived(
                &FrameWebMessageReceivedEventHandler::create(Box::new(move |_, a| {
                    note(&c2, false, a);
                    Ok(())
                })),
                &mut frame_token,
            )?;
            bump(&c.hooks);
            Ok(())
        })),
        &mut token,
    )?;
    let c = counts.clone();
    web.add_DocumentTitleChanged(
        &DocumentTitleChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(w) = sender {
                let mut s = PWSTR::null();
                w.DocumentTitle(&mut s)?;
                if take_pwstr(s) == "all-attempted" {
                    c.finished.set(true);
                }
            }
            Ok(())
        })),
        &mut token,
    )?;
    web.NavigateToString(&HSTRING::from(HTML))?;
    wait(|| counts.finished.get(), 15)?;
    let grace = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < grace {
        poll();
    }
    let expected = u32::from(enabled);
    let ok = counts.hooks.get() == 2
        && counts.unexpected.get() == 0
        && [counts.top.get(), counts.same.get(), counts.opaque.get()] == [expected; 3];
    println!(
        "enabled={enabled} attempted=3 hooks={} top={} same={} opaque={} unexpected={} pass={ok}",
        counts.hooks.get(),
        counts.top.get(),
        counts.same.get(),
        counts.opaque.get(),
        counts.unexpected.get()
    );
    ctrl.Close()?;
    Ok(ok)
}
unsafe fn probe(profile: &Path) -> Outcome<()> {
    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    let hwnd = CreateWindowExW(
        0,
        class.as_ptr(),
        class.as_ptr(),
        WS_OVERLAPPEDWINDOW,
        0,
        0,
        420,
        260,
        null_mut(),
        null_mut(),
        null_mut(),
        null(),
    );
    if hwnd.is_null() {
        return Err("cannot create disposable test window".into());
    }
    let slot = Rc::new(RefCell::new(None));
    let out = slot.clone();
    CreateCoreWebView2EnvironmentWithOptions(
        PCWSTR::null(),
        &HSTRING::from(profile.to_string_lossy().as_ref()),
        None,
        &CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |r, env| {
            *out.borrow_mut() =
                Some(r.and_then(|_| env.ok_or(windows::Win32::Foundation::E_POINTER.into())));
            Ok(())
        })),
    )?;
    wait(|| slot.borrow().is_some(), 30)?;
    let env = slot.borrow_mut().take().ok_or("no environment")??;
    let mut folder = PWSTR::null();
    env.cast::<ICoreWebView2Environment7>()?
        .UserDataFolder(&mut folder)?;
    if Path::new(&take_pwstr(folder)).canonicalize()? != profile.canonicalize()? {
        return Err("profile redirected; no navigation".into());
    }
    let mut version = PWSTR::null();
    env.BrowserVersionString(&mut version)?;
    println!("Evergreen={}", take_pwstr(version));
    let positive = trial(&env, HWND(hwnd), true)?;
    let negative = trial(&env, HWND(hwnd), false)?;
    DestroyWindow(hwnd);
    if !positive || !negative {
        return Err("positive or negative control failed".into());
    }
    Ok(())
}
fn main() -> Outcome<()> {
    if std::env::vars_os().any(|(k, _)| {
        k.to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("WEBVIEW2_")
    }) {
        return Err("run only in clean QA environment; existing WebView2 override".into());
    }
    let profile = std::env::temp_dir().join(format!(
        "NexoraProbe-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    fs::create_dir(&profile)?;
    let r = unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let result = probe(&profile);
        CoUninitialize();
        result
    };
    let mut clean = false;
    for _ in 0..40 {
        if fs::remove_dir_all(&profile).is_ok() {
            clean = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    if !clean {
        return Err("owned QA folder still locked; do not claim clean completion".into());
    }
    r
}
