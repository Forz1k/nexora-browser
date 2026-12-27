> **0.4 native design · private qualification candidate.** Source branch only, not a public release. See [native design scope and evidence](specs/004-native-design/spec.md).

# NEXORA Browser 0.4

The menu switches between top tabs and two sidebar layouts. Ctrl+I opens the native Resource Center. Settings → General can start in a local tab list without loading sites. Appearance changes apply to the existing native window. Ctrl+F opens in-page search when supported by the installed WebView2 runtime. The optional source-candidate [NEXORA appearance handoff](docs/nexora-appearance-handoff.md) imports only a user-selected existing Studio appearance profile after separate confirmation.

V0.3: [Resource Engine](specs/003-resource-engine/ADR-001.md) · [Qualification](benchmarks/RESOURCE_LAB.md). Private QA, not release-approved.

[Русский](README.ru.md) · [Architecture](ARCHITECTURE.md) · [Threat model](docs/threat-model.md) · [Test protocol](benchmarks/README.md)

An experimental native Windows x64 browser. The start surface uses Win32 controls and GDI. The first navigation creates an Evergreen WebView2 environment. Tabs can share a profile, sleep on request and return as unloaded locations after restart. Office Lite requests a lower memory target for unpinned background pages.

**Unsigned QA software.** Use disposable profiles and synthetic data. No stable release or broad website compatibility claim. Embedded sign-in, DRM, extensions, print and media workflows require separate qualification. Public landing pages cannot establish account access.

## Build

Use an updated x64 Windows machine, stable Rust, Cargo and WebView2 Evergreen. The recommended development shell has Microsoft C++ build tools and Windows SDK for x64. No installer is needed for NEXORA. Install dependencies only under applicable organization policy.

```powershell
./scripts/Build.ps1
./target/release/nexora.exe --qa
```

For GNU Rust see [the build notes](docs/build.md). Keep the matching WebView2Loader.dll next to the GNU executable. No Python, Node, .NET or other NEXORA product is required to run the browser. A missing runtime produces an error on first use. Check [Microsoft distribution options](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution) with your administrator.

## Use

|Action|Shortcut|
|---|---|
|Address or Google search|Ctrl+L or F6, then Enter|
|New / close|Ctrl+T / Ctrl+W|
|Next / previous tab|Ctrl+Tab / Ctrl+Shift+Tab|
|Back / forward|Alt+Left / Alt+Right|
|Reload / stop|F5 or Ctrl+R / Esc|
|Switch Balanced and Office Lite|Ctrl+M|
|Pin protection / diagnostics|Ctrl+D / Ctrl+I|

Use the Сон button to suspend an inactive page after confirmation. The shell switches away first. Sound, pinning and loading can prevent suspension. Save work before closing tabs or the app. Six tabs are visible per group. Use keyboard cycling to reach other groups.

## Status

Review [limitations](SECURITY.md), [storage](PRIVACY.md), [roadmap](ROADMAP.md) and [contributing](CONTRIBUTING.md). The engineering branch is `feature/v0.1-foundation`. Owner approval is required to merge or release.

Project licensing is pending owner approval. MIT OR Apache-2.0 is proposed for original Rust code only. No project license is granted yet. Existing third-party licenses remain applicable. See [notices](THIRD_PARTY_NOTICES.md).
