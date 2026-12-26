# Third-party notices

Original Rust code has no approved project license yet. The proposed MIT OR Apache-2.0 choice does not relicense dependencies. Preserve copyright, notice, attribution and applicable license terms in source and binary distribution. Distribution requires final review.

- Cargo.lock records the exact graph. The QA package includes a dependency inventory, checksums and crate license texts. MIT options apply to many dual-licensed crates. ICU4X data and related crates require Unicode-3.0 notices. A duplicate syn major version in the macro graph is reviewed as a build-time warning.
- [webview2-rs](https://github.com/wravery/webview2-rs) provides MIT-licensed bindings and callback macros. See [the upstream license](docs/licenses/WebView2-Rust.txt).
- Microsoft WebView2 SDK 1.0.3800.47 supplies the signed x64 loader. Include its LICENSE and NOTICE from the matching Microsoft.Web.WebView2 NuGet package. The GNU build needs the DLL. MSVC links the loader statically. Evergreen itself is external and subject to Microsoft's terms.
- [Lucide](https://github.com/lucide-icons/lucide/tree/d12716834ef2abe45c351e72f023ab69b6738fe2/icons) geometry for arrows, plus, close, search and reload was adapted to GDI coordinates. See [ISC and MIT notices](docs/licenses/Lucide.txt). Segoe UI is accessed as a Windows system font.
- Rust standard library, compiler runtime and GNU startup objects have separate upstream terms. Review their notices before any public binary distribution. Spec Kit and the Python diagnostic dependencies are engineering tools only.

No CEF, Servo, ad-blocking lists, third-party browser binaries, user profiles or browser installation media are bundled.
