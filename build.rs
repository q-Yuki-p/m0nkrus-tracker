fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");

    // `#[cfg(target_os = ...)]` in a build script reflects the *host* machine,
    // not the compile target, so it breaks cross-compiling (e.g. Linux ->
    // x86_64-pc-windows-gnu). Cargo exposes the real target at runtime instead.
    let target_is_windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");

    if target_is_windows && std::path::Path::new("assets/icon.ico").exists() {
        winresource::WindowsResource::new()
            .set_icon("assets/icon.ico")
            .compile()
            .expect("failed to compile Windows resources");
    }
}
