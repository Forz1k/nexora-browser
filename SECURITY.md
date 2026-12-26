# Security and support

This is unsigned, experimental software. Do not enter credentials or sensitive data. Use patched Windows and a supported Evergreen runtime. Follow enterprise controls. Do not disable sandboxing, isolation, TLS checks, SmartScreen, enterprise proxy rules or endpoint protection.

The shell accepts HTTP(S) top-level navigation, disables host objects, web messages, default context menus, saved passwords and autofill, and rejects new windows, downloads, external URI launches, screen capture, permission prompts and invalid certificates. This costs compatibility. The absence of a native message handler is a separate protection. A JavaScript object can still be visible on a page. TLS does not establish that a site is trustworthy.

The shell never promotes a page to a borderless fullscreen OS window. Clipboard behavior under a real user gesture, file upload pickers, drag-and-drop restrictions, embedded subframes and PDF actions need further review. No claims about SmartScreen coverage, protected playback or certificate pinning. See the [threat model](docs/threat-model.md).

Report sensitive defects through GitHub private vulnerability reporting if available. Otherwise request a private contact channel without posting details. Do not attach account data, real addresses, tokens, dumps or profiles to public issues.

Review security advisories before each candidate and after runtime changes. Keep Evergreen updates enabled, restart the application to adopt a new version and rerun the matrix. Stop testing untrusted sites when a relevant patch is unavailable. A future CEF build requires tracking upstream Chromium patches, rebuilding the entire sandboxed bundle and validating subprocess isolation before distribution. A signed installer, signed update manifests, verified rollback protection and independent testing are release gates.

## 0.2 controls
Before attachment: read back messaging, host objects, external drop, DevTools,
context menus, script dialogs, autofill, password saving and browser accelerators.
HTTP(S) top-level only; subframes may additionally use about:blank, about:srcdoc
and HTTP(S)-origin blob URLs. API availability alone is not proof of enforcement.
No handler in the production executable processes web messages. A separate QA-only
example counts fixed events in an isolated profile, with positive and negative
controls; it provides no OS actions. Downloads and popups remain blocked, since
MOTW/reputation, target collision and opener isolation are not qualified.

## 0.5: local filter, not a new trust provider
Shield Off is the default, including migrated sessions. Basic only affects supported HTTP(S) subresources; exceptions never grant device/download/permission/TLS rights. Rules are compiled-in, limited and immutable, with no imported script, filter downloader, MITM, extension, host modification or external reputation service. If hook registration fails, original WebView security settings remain required and the native page reports interception unavailable. See specs/005-shield-office for scope and sources.

File downloads remain **blocked** before storage (including PDF/Office). File provenance and Windows Attachment Services/OS policy handling at a confirmed destination have not been independently qualified. No opening, print-to-file or export shortcut has been added to bypass the gate.
