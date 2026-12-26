//! Optional build tool for Windows GNU developer machines with Zig on PATH.
fn main() -> std::io::Result<()> {
    let code = std::process::Command::new("zig")
        .arg("dlltool")
        .args(std::env::args_os().skip(1))
        .status()?
        .code()
        .unwrap_or(1);
    std::process::exit(code);
}
