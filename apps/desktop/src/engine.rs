//! COM objects never leave the UI apartment. Callbacks post owned events.
use crate::{emit, Event};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    core::{Interface, Result, BOOL, HSTRING, PCWSTR, PWSTR},
    Win32::Foundation::HWND,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
pub type Environment = ICoreWebView2Environment;
pub type Controller = ICoreWebView2Controller;
pub struct View {
    pub ctrl: Controller,
    pub web: ICoreWebView2,
}
impl Drop for View {
    fn drop(&mut self) {
        unsafe {
            let _ = self.ctrl.Close();
        }
    }
}
pub unsafe fn start(hwnd: HWND, path: &str) -> Result<()> {
    let expected = std::path::PathBuf::from(path);
    std::fs::create_dir_all(&expected).map_err(|_| windows::Win32::Foundation::E_ACCESSDENIED)?;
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
                matches!((expected.canonicalize(), actual.canonicalize()), (Ok(a), Ok(b)) if a == b)
            });
            emit(hwnd.0, Event::Environment(verified));
            Ok(())
        })),
    )
}
pub unsafe fn create(hwnd: HWND, env: &Environment, id: u64) -> Result<()> {
    env.CreateCoreWebView2Controller(
        hwnd,
        &CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |result, ctrl| {
            emit(hwnd.0, Event::Ready(id, result.ok().and(ctrl)));
            Ok(())
        })),
    )
}

pub unsafe fn attach(hwnd: HWND, id: u64, ctrl: Controller) -> Result<View> {
    let web = ctrl.CoreWebView2()?;
    let settings = web.Settings()?;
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
                if a.Uri(&mut uri).is_err() || browser_core::checked(&take_pwstr(uri)).is_none() {
                    a.SetCancel(true)?;
                    emit(hwnd.0, Event::Notice(id, "Схема или адрес запрещены"));
                } else {
                    let mut n = 0;
                    a.NavigationId(&mut n)?;
                    emit(hwnd.0, Event::Started(id, n))
                }
            }
            Ok(())
        })),
        &mut token,
    )?;
    web.add_NavigationCompleted(
        &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
            if let Some(a) = args {
                let mut ok = BOOL(0);
                let mut n = 0;
                a.NavigationId(&mut n)?;
                a.IsSuccess(&mut ok)?;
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
                    emit(hwnd.0, Event::Source(id, u.into()))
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
                            && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                    })
                    .take(96)
                    .collect();
                emit(hwnd.0, Event::Title(id, t))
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
                        emit(hwnd.0, Event::Command(cmd))
                    }
                }
            }
            Ok(())
        })),
        &mut token,
    )?;
    Ok(View { ctrl, web })
}
impl View {
    pub unsafe fn show(&self, show: bool, low: bool) -> Result<()> {
        if show {
            self.web.cast::<ICoreWebView2_3>()?.Resume()?
        }
        self.ctrl.SetIsVisible(show)?;
        self.web
            .cast::<ICoreWebView2_19>()?
            .SetMemoryUsageTargetLevel(if !show && low {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
            } else {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
            })
    }
    pub unsafe fn audio(&self) -> Result<bool> {
        let mut b = BOOL(0);
        self.web
            .cast::<ICoreWebView2_8>()?
            .IsDocumentPlayingAudio(&mut b)?;
        Ok(b.as_bool())
    }
    pub unsafe fn sleep(&self, hwnd: HWND, id: u64, ticket: u64) -> Result<()> {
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
