# Build and verification

The shell targets x64 Windows. Use a supported patched OS with Microsoft WebView2 Evergreen. Development tools below are separate from runtime requirements. Follow your organization’s installation and script policies.

## MSVC

Install stable Rust with MSVC x64 support, rustfmt, Clippy, Visual C++ build tools and Windows SDK in an authorized development environment. From a developer shell run the following.

```powershell
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test --workspace --locked
cargo build --release --locked
.\target\release\nexora.exe --qa
```

MSVC uses the static Microsoft loader selected by webview2-com-sys. Windows CI performs these build checks and a separate supply chain job. It does not open real websites.

## Windows GNU

The QA path uses stable Rust 1.100.1 for x86_64-pc-windows-gnu with rustup’s self-contained CRT and rust-lld. A working llvm-dlltool named dlltool.exe must be on PATH. The bundled GNU dlltool can require an external assembler. A local adapter for Zig 0.14.1 is included in scripts for developer environments that already have Zig. It forwards arguments unchanged to zig dlltool. Use either a working LLVM tool or the adapter. Do not mix LLVM import archives with an untested linker. The project selects rust-lld for GNU and suppresses PE timestamps.

```powershell
New-Item -ItemType Directory -Force .local/bin | Out-Null
rustc scripts/zig-dlltool.rs -o .local/bin/dlltool.exe
$env:PATH = "$PWD\.local\bin;$env:PATH"
.\scripts\Build.ps1 -Verify
.\target\release\nexora.exe --qa
```

The build script verifies the x64 loader hash and copies it next to the executable. GNU tests can also require the DLL on the test process search path. The default script builds without the optional checks. For -Verify put cargo-audit 0.23.0 and cargo-deny 0.22.3 on PATH. The CI workflow pins release archive digests. Network access is needed for an initial fetch and current advisory data. No secrets are needed.

Commit Cargo.lock. Compare releases only with the same host target, compiler, tool versions, source, flags and dependency cache path. Formatting, source paths, timestamps, loader selection and native toolchains can affect binary identity. Recreate a clean tree with git archive at the recorded SHA. The private package supplies a SHA-256 manifest. Hashes establish consistency against a trusted copy, not publisher identity.

## Spec Kit

Specify CLI 1.5.1 initialized an isolated Codex scaffold. Project-authored artifacts live under .specify/memory and specs/001-foundation. Generated agent instructions and machine-local state stay out of version control. To repeat the prerequisite check from the repository root with the CLI installed, initialize the disposable scaffold once.

```powershell
New-Item -ItemType Directory -Force .local | Out-Null
Push-Location .local
specify init toolkit --integration codex --non-interactive --ignore-agent-tools
Pop-Location
$env:SPECIFY_FEATURE_DIRECTORY = 'specs/001-foundation'
.\.local\toolkit\.specify\scripts\powershell\check-prerequisites.ps1 -Json -RequireSpec -RequireTasks -IncludeTasks
```

Use the [Spec Kit SDD process](https://github.github.com/spec-kit/) for specification, plan, tasks, implementation and convergence. The CLI prerequisite check discovers documents. It cannot certify requirements or test results.
