//! COM objects never leave the UI apartment. Callbacks post owned events.
use crate::{emit, Event, Key};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    core::{Interface, Result, BOOL, HSTRING, PCWSTR, PWSTR},
    Win32::Foundation::HWND,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
pub type Environment = ICoreWebView2Environment;
pub type Controller = ICoreWebView2Controller;
pub struct View {
    pub document: std::rc::Rc<crate::shield_runtime::Document>,
    pub adjusted_zoom: std::cell::Cell<bool>,
    pub ctrl: Controller,
    pub web: ICoreWebView2,
    requested_low: std::cell::Cell<bool>,
    audio_observed: bool,
    pub visible: std::cell::Cell<Option<bool>>,
    hint_attempt: std::cell::Cell<Option<(bool, windows::core::HRESULT)>>,
    closed: std::cell::Cell<bool>,
}
impl Drop for View {
    fn drop(&mut self) {
        unsafe {
            self.document.closed.set(true);
            if !self.closed.get() {
                let _ = self.ctrl.Close();
            }
        }
    }
}
pub unsafe fn start(hwnd: HWND, path: &str, epoch: u64) -> Result<()> {
    // The Windows shell presents Evergreen only. Do not inherit caller-provided
    // loader paths, remote debugging pipes, runtime choices or extra switches.
    // Enterprise machine policy is a separately trusted boundary; do not bypass it.
    if std::env::vars_os().any(|(key, value)| {
        key.to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("WEBVIEW2_")
            && !value.is_empty()
    }) {
        return Err(windows::Win32::Foundation::E_ACCESSDENIED.into());
    }
    let expected = std::path::PathBuf::from(path);
    for p in expected.ancestors() {
        match browser_core::safe_entry(p) {
            Ok(()) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(_) => return Err(windows::Win32::Foundation::E_ACCESSDENIED.into()),
        }
    }
    std::fs::create_dir_all(&expected).map_err(|_| windows::Win32::Foundation::E_ACCESSDENIED)?;
    if expected
        .ancestors()
        .any(|entry| browser_core::safe_entry(entry).is_err())
    {
        return Err(windows::Win32::Foundation::E_ACCESSDENIED.into());
    }
    CreateCoreWebView2EnvironmentWithOptions(
        PCWSTR::null(),
        &HSTRING::from(path),
        None,
        &CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |result, env| {
            // Policy or an environment override can redirect the user data directory.
            // Never navigate in a profile other than the one the shell locked.
            let verified = result.ok().and(env).filter(|e| {
                let mut actual = PWSTR::null();
                if e.cast::<ICoreWebView2Environment7>()
                    .and_then(|v| v.UserDataFolder(&mut actual))
                    .is_err()
                {
                    return false;
                }
                let actual = std::path::PathBuf::from(take_pwstr(actual));
                if expected
                    .ancestors()
                    .any(|p| browser_core::safe_entry(p).is_err())
                    || actual
                        .ancestors()
                        .any(|p| browser_core::safe_entry(p).is_err())
                {
                    return false;
                }
                matches!((expected.canonicalize(), actual.canonicalize()), (Ok(a), Ok(b)) if a == b)
            });
            emit(hwnd.0, Event::Environment(epoch, verified));
            Ok(())
        })),
    )
}
pub unsafe fn create(hwnd: HWND, env: &Environment, id: Key) -> Result<()> {
    env.CreateCoreWebView2Controller(
        hwnd,
        &CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |result, ctrl| {
            emit(hwnd.0, Event::Ready(id, result.ok().and(ctrl)));
            Ok(())
        })),
    )
}

// Compiled, immutable payloads only. NEVER authorize a general data origin,
/// user-supplied data, redirects, file paths or HTTP sites on this controller.
pub fn reader_uri(lab: bool) -> &'static str {
    use std::sync::OnceLock;
    static GUIDE: OnceLock<String> = OnceLock::new();
    static LAB: OnceLock<String> = OnceLock::new();
    (if lab { &LAB } else { &GUIDE }).get_or_init(|| {
        let html = if lab {
            include_str!("../assets/reading-card.html")
                .replace("<!--ROWS-->", &"<p>NEXORA reference row.</p>".repeat(4096))
        } else {
            include_str!("../assets/guide.html").to_string()
        };
        // RFC3986 unreserved ASCII only. No raw ?, #, %, whitespace or Unicode.
        const SAFE: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
            .remove(b'-')
            .remove(b'.')
            .remove(b'_')
            .remove(b'~');
        format!(
            "data:text/html;charset=utf-8,{}",
            percent_encoding::utf8_percent_encode(&html, SAFE)
        )
    })
}
pub unsafe fn attach(
    hwnd: HWND,
    id: Key,
    ctrl: Controller,
    env: &Environment,
    shield: std::rc::Rc<crate::shield_runtime::Profile>,
    expected_reader: Option<&'static str>,
) -> Result<View> {
    let reader = expected_reader.is_some();
    let web = ctrl.CoreWebView2()?;
    let settings = web.Settings()?;
    if reader {
        settings.SetIsScriptEnabled(false)?;
        let mut scripts = BOOL(1);
        settings.IsScriptEnabled(&mut scripts)?;
        if scripts.as_bool() {
            return Err(windows::Win32::Foundation::E_ACCESSDENIED.into());
        }
    }
    settings.SetIsWebMessageEnabled(false)?;
    settings.SetAreHostObjectsAllowed(false)?;
    let mut messages = BOOL(1);
    let mut objects = BOOL(1);
    settings.IsWebMessageEnabled(&mut messages)?;
    settings.AreHostObjectsAllowed(&mut objects)?;
    if messages.as_bool() || objects.as_bool() {
        return Err(windows::Win32::Foundation::E_ACCESSDENIED.into());
    }
    ctrl.cast::<ICoreWebView2Controller4>()?
        .SetAllowExternalDrop(false)?;
    settings.SetAreDevToolsEnabled(false)?;
    settings.SetAreDefaultContextMenusEnabled(false)?;
    settings.SetAreDefaultScriptDialogsEnabled(false)?;
    settings
        .cast::<ICoreWebView2Settings3>()?
        .SetAreBrowserAcceleratorKeysEnabled(false)?;
    let privacy = settings.cast::<ICoreWebView2Settings4>()?;
    privacy.SetIsPasswordAutosaveEnabled(false)?;
    privacy.SetIsGeneralAutofillEnabled(false)?;
    // Refuse to attach when required settings were overridden by policy.
    let mut enabled = BOOL(1);
    ctrl.cast::<ICoreWebView2Controller4>()?
        .AllowExternalDrop(&mut enabled)?;
    if enabled.as_bool() {
        return Err(windows::Win32::Foundation::E_ACCESSDENIED.into());
    }
    macro_rules! deny_enabled {
        ($get:expr) => {{
            let mut b = BOOL(1);
            $get(&mut b)?;
            if b.as_bool() {
                return Err(windows::Win32::Foundation::E_ACCESSDENIED.into());
            }
        }};
    }
    deny_enabled!(|p| settings.AreDevToolsEnabled(p));
    deny_enabled!(|p| settings.AreDefaultContextMenusEnabled(p));
    deny_enabled!(|p| settings.AreDefaultScriptDialogsEnabled(p));
    deny_enabled!(|p| privacy.IsPasswordAutosaveEnabled(p));
    deny_enabled!(|p| privacy.IsGeneralAutofillEnabled(p));
    deny_enabled!(|p| settings
        .cast::<ICoreWebView2Settings3>()?
        .AreBrowserAcceleratorKeysEnabled(p));
    let generation = std::rc::Rc::new(std::cell::Cell::new(0u64));
    let document = std::rc::Rc::new(crate::shield_runtime::Document::default());
    if !reader {
        document.hooked.set(
            crate::shield_runtime::install(&web, env, shield, document.clone(), generation.clone())
                .is_ok(),
        );
    }
    let doc_start = document.clone();
    let nav_start = generation.clone();
    let nav_source = generation.clone();
    let mut token = 0;
    web.cast::<ICoreWebView2_27>()?.add_ScreenCaptureStarting(
        &ScreenCaptureStartingEventHandler::create(Box::new(move |_, a| {
            if let Some(a) = a {
                a.SetCancel(true)?;
                a.SetHandled(true)?;
                emit(hwnd.0, Event::Notice(id, "Захват экрана запрещён"));
            }
            Ok(())
        })),
        &mut token,
    )?;
    web.add_NavigationStarting(
        &NavigationStartingEventHandler::create(Box::new(move |_, args| {
            if let Some(a) = args {
                let mut uri = PWSTR::null();
                let url = a.Uri(&mut uri).ok().map(|_| take_pwstr(uri));
                if !url.as_deref().is_some_and(|s| {
                    if let Some(expected) = expected_reader {
                        s == expected
                    } else {
                        browser_core::checked(s).is_some()
                    }
                }) {
                    a.SetCancel(true)?;
                    emit(hwnd.0, Event::Notice(id, "Схема или адрес запрещены"));
                } else {
                    let mut n = 0;
                    a.NavigationId(&mut n)?;
                    if n >= nav_start.get() {
                        doc_start.clear();
                        nav_start.set(n);
                    }
                    emit(hwnd.0, Event::Started(id, n))
                }
            }
            Ok(())
        })),
        &mut token,
    )?;
    web.add_FrameNavigationStarting(
        &NavigationStartingEventHandler::create(Box::new(move |_, args| {
            if let Some(a) = args {
                let mut p = PWSTR::null();
                if reader || a.Uri(&mut p).is_err() || !browser_core::frame_allowed(&take_pwstr(p))
                {
                    a.SetCancel(true)?;
                    emit(
                        hwnd.0,
                        Event::Notice(id, "Схема вложенной страницы запрещена"),
                    );
                }
            }
            Ok(())
        })),
        &mut token,
    )?;
    let audio_observed = web
        .cast::<ICoreWebView2_8>()
        .and_then(|v| {
            v.add_IsDocumentPlayingAudioChanged(
                &IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |sender, _| {
                    let audio = sender
                        .and_then(|s| s.cast::<ICoreWebView2_8>().ok())
                        .and_then(|v| {
                            let mut b = BOOL(0);
                            v.IsDocumentPlayingAudio(&mut b).ok().map(|_| b.as_bool())
                        })
                        .unwrap_or(true);
                    emit(hwnd.0, Event::Sound(id, audio));
                    Ok(())
                })),
                &mut token,
            )
        })
        .is_ok();
    web.add_NavigationCompleted(
        &NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
            if let Some(a) = args {
                let mut ok = BOOL(0);
                let mut n = 0;
                a.NavigationId(&mut n)?;
                a.IsSuccess(&mut ok)?;
                if reader && ok.as_bool() {
                    if let Some(web) = sender {
                        let mut p = PWSTR::null();
                        if web.DocumentTitle(&mut p).is_ok() {
                            let title = take_pwstr(p);
                            // Accept the SDK's actual title only, not a synthesized readiness signal.
                            if matches!(title.as_str(), "NEXORA READER READY" | "Справка NEXORA")
                            {
                                emit(hwnd.0, Event::Title(id, n, title))
                            }
                        }
                    }
                }
                emit(hwnd.0, Event::Done(id, n, ok.as_bool()))
            }
            Ok(())
        })),
        &mut token,
    )?;
    web.add_SourceChanged(
        &SourceChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(s) = sender {
                let mut uri = PWSTR::null();
                s.Source(&mut uri)?;
                let url = take_pwstr(uri);
                if let Some(u) = browser_core::checked(&url) {
                    emit(hwnd.0, Event::Source(id, nav_source.get(), u.into()))
                }
            }
            Ok(())
        })),
        &mut token,
    )?;
    web.add_DocumentTitleChanged(
        &DocumentTitleChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(s) = sender {
                let mut p = PWSTR::null();
                s.DocumentTitle(&mut p)?;
                let t = take_pwstr(p)
                    .chars()
                    .filter(|c| {
                        !c.is_control()
                            && !matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                    })
                    .take(96)
                    .collect();
                emit(hwnd.0, Event::Title(id,generation.get(),t))
            }
            Ok(())
        })),
        &mut token,
    )?;
    web.add_ProcessFailed(
        &ProcessFailedEventHandler::create(Box::new(move |_, a| {
            if let Some(a) = a {
                let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                a.ProcessFailedKind(&mut kind)?;
                if matches!(
                    kind,
                    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                        | COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED
                ) {
                    emit(
                        hwnd.0,
                        Event::Crash(
                            id,
                            kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
                        ),
                    )
                } else {
                    emit(
                        hwnd.0,
                        Event::Notice(id, "Сбой дочернего процесса WebView2"),
                    )
                }
            }
            Ok(())
        })),
        &mut token,
    )?;
    web.add_NewWindowRequested(
        &NewWindowRequestedEventHandler::create(Box::new(move |_, a| {
            if let Some(a) = a {
                a.SetHandled(true)?;
                emit(hwnd.0, Event::Notice(id, "Новое окно заблокировано"))
            }
            Ok(())
        })),
        &mut token,
    )?;
    web.add_PermissionRequested(
        &PermissionRequestedEventHandler::create(Box::new(move |_, a| {
            if let Some(a) = a {
                a.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                if let Ok(v) = a.cast::<ICoreWebView2PermissionRequestedEventArgs3>() {
                    v.SetSavesInProfile(false)?;
                }
                emit(
                    hwnd.0,
                    Event::Notice(id, "Доступ к устройству или данным запрещён"),
                )
            }
            Ok(())
        })),
        &mut token,
    )?;
    web.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
        &DownloadStartingEventHandler::create(Box::new(move |_, a| {
            if let Some(a) = a {
                a.SetCancel(true)?;
                a.SetHandled(true)?;
                emit(
                    hwnd.0,
                    Event::Notice(id, "Загрузки файлов отключены в версии QA"),
                )
            }
            Ok(())
        })),
        &mut token,
    )?;
    web.cast::<ICoreWebView2_14>()?
        .add_ServerCertificateErrorDetected(
            &ServerCertificateErrorDetectedEventHandler::create(Box::new(move |_, a| {
                if let Some(a) = a {
                    a.SetAction(COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_CANCEL)?;
                    emit(hwnd.0, Event::Notice(id, "Ошибка сертификата TLS"))
                }
                Ok(())
            })),
            &mut token,
        )?;
    web.cast::<ICoreWebView2_18>()?
        .add_LaunchingExternalUriScheme(
            &LaunchingExternalUriSchemeEventHandler::create(Box::new(move |_, a| {
                if let Some(a) = a {
                    a.SetCancel(true)?;
                    emit(hwnd.0, Event::Notice(id, "Внешний протокол запрещён"))
                }
                Ok(())
            })),
            &mut token,
        )?;
    ctrl.add_AcceleratorKeyPressed(
        &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, a| {
            if let Some(a) = a {
                let mut key = 0;
                let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
                a.VirtualKey(&mut key)?;
                a.KeyEventKind(&mut kind)?;
                if matches!(
                    kind,
                    COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                        | COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
                ) {
                    if let Some(cmd) = crate::shortcut(
                        key,
                        GetKeyState(17) < 0,
                        GetKeyState(18) < 0,
                        GetKeyState(16) < 0,
                    ) {
                        a.SetHandled(true)?;
                        emit(hwnd.0, Event::Accelerator(id, cmd))
                    }
                }
            }
            Ok(())
        })),
        &mut token,
    )?;
    Ok(View {
        adjusted_zoom: Default::default(),
        document,
        ctrl,
        web,
        requested_low: std::cell::Cell::new(false),
        audio_observed,
        visible: Default::default(),
        hint_attempt: Default::default(),
        closed: Default::default(),
    })
}
impl View {
    pub unsafe fn zoom(&self, command: usize) -> Result<f64> {
        use crate::shield_runtime::{ZOOM_IN, ZOOM_OUT};
        let mut current = 1.0;
        self.ctrl.ZoomFactor(&mut current)?;
        let next = match command {
            ZOOM_IN => (current * 1.25_f64).clamp(0.5, 3.0),
            ZOOM_OUT => (current / 1.25_f64).clamp(0.5, 3.0),
            _ => 1.0,
        };
        self.ctrl.SetZoomFactor(next)?;
        self.ctrl.ZoomFactor(&mut current)?;
        Ok(current)
    }

    /// Chromium owns its find bar; no frame script or page content flows through the shell.
    pub unsafe fn find_bar(&self, env: &Environment, hwnd: HWND, key: Key) -> Result<()> {
        let options = env
            .cast::<ICoreWebView2Environment15>()?
            .CreateFindOptions()?;
        options.SetFindTerm(&HSTRING::from(""))?;
        options.SetSuppressDefaultFindDialog(false)?;
        let find = self.web.cast::<ICoreWebView2_28>()?.Find()?;
        find.Start(
            &options,
            &FindStartCompletedHandler::create(Box::new(move |result| {
                if result.is_err() {
                    emit(
                        hwnd.0,
                        Event::Notice(key, "Не удалось открыть поиск WebView2"),
                    );
                }
                Ok(())
            })),
        )
    }

    pub unsafe fn visibility(&self, desired: bool) -> Result<()> {
        if self.visible.get() != Some(desired) {
            self.ctrl.SetIsVisible(desired)?;
            self.visible.set(Some(desired));
        }
        Ok(())
    }
    pub unsafe fn actually_hidden(&self) -> bool {
        let mut visible = BOOL(1);
        self.visible.get() == Some(false)
            && self.ctrl.IsVisible(&mut visible).is_ok()
            && !visible.as_bool()
    }
    pub unsafe fn resume(&self) -> Result<()> {
        let api = self.web.cast::<ICoreWebView2_3>()?;
        api.Resume()?;
        let mut suspended = BOOL(1);
        api.IsSuspended(&mut suspended)?;
        if suspended.as_bool() {
            return Err(windows::Win32::Foundation::E_FAIL.into());
        }
        Ok(())
    }
    pub unsafe fn close_confirmed(&self) -> Result<()> {
        self.ctrl.Close()?;
        self.document.closed.set(true);
        self.closed.set(true);
        Ok(())
    }
    pub unsafe fn hint(&self, low: bool) -> Result<()> {
        self.requested_low.set(low);
        if let Some((previous, hr)) = self.hint_attempt.get() {
            if previous == low {
                return hr.ok();
            }
        }
        let result = self.web.cast::<ICoreWebView2_19>().and_then(|m| {
            m.SetMemoryUsageTargetLevel(if low {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
            } else {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
            })
        });
        self.hint_attempt.set(Some((
            low,
            result
                .as_ref()
                .err()
                .map_or(windows::Win32::Foundation::S_OK, |e| e.code()),
        )));
        result
    }
    pub unsafe fn suspended(&self) -> Result<bool> {
        let mut b = BOOL(0);
        self.web.cast::<ICoreWebView2_3>()?.IsSuspended(&mut b)?;
        Ok(b.as_bool())
    }
    pub unsafe fn hint_status(&self) -> String {
        let wanted = if self.requested_low.get() {
            "LOW"
        } else {
            "NORMAL"
        };
        let actual = self
            .web
            .cast::<ICoreWebView2_19>()
            .and_then(|m| {
                let mut level = COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL::default();
                m.MemoryUsageTargetLevel(&mut level)?;
                Ok(if level == COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW {
                    "LOW"
                } else if level == COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL {
                    "NORMAL"
                } else {
                    "OTHER"
                })
            })
            .unwrap_or("UNAVAILABLE");
        format!("Запрошено: {wanted}; Runtime сообщает: {actual}. Это цель, не фактическая RAM.")
    }
    pub unsafe fn audio(&self) -> Result<bool> {
        if !self.audio_observed {
            return Err(windows::Win32::Foundation::E_NOINTERFACE.into());
        }
        let mut b = BOOL(0);
        self.web
            .cast::<ICoreWebView2_8>()?
            .IsDocumentPlayingAudio(&mut b)?;
        Ok(b.as_bool())
    }
    pub unsafe fn sleep(&self, hwnd: HWND, id: Key, ticket: u64) -> Result<()> {
        self.web
            .cast::<ICoreWebView2_3>()?
            .TrySuspend(&TrySuspendCompletedHandler::create(Box::new(
                move |r, ok| {
                    emit(hwnd.0, Event::Slept(id, ticket, r.is_ok() && ok));
                    Ok(())
                },
            )))
    }
}

pub unsafe fn process_count(env: &Environment) -> Result<u32> {
    let set = env.cast::<ICoreWebView2Environment8>()?.GetProcessInfos()?;
    let mut n = 0;
    set.Count(&mut n)?;
    Ok(n)
}

pub unsafe fn process_ids(env: &Environment) -> Result<Vec<u32>> {
    let infos = env.cast::<ICoreWebView2Environment8>()?.GetProcessInfos()?;
    let mut count = 0;
    infos.Count(&mut count)?;
    if count > 4096 {
        return Err(windows::Win32::Foundation::E_FAIL.into());
    }
    let mut result = Vec::new();
    for i in 0..count {
        let info = infos.GetValueAtIndex(i)?;
        let mut pid = 0;
        info.ProcessId(&mut pid)?;
        if pid > 0 {
            result.push(pid as u32);
        }
    }
    Ok(result)
}

/// Runtime's own version text, not an engine inferred from the machine registry.
pub unsafe fn version(env: &Environment) -> Option<String> {
    let mut p = PWSTR::null();
    env.BrowserVersionString(&mut p).ok()?;
    Some(
        take_pwstr(p)
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || ". -".contains(*c))
            .take(72)
            .collect(),
    )
}
