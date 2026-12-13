//! macOS: whisper.cpp's Metal backend checks the OS version at run time (`@available`), which compiles to a call to
//! `__isPlatformVersionAtLeast` once the deployment target is older than the build machine (the app targets macOS 14).
//! That function lives in clang's runtime library, which rustc does not link (`-nodefaultlibs`), so it is linked here.

fn main() -> Result<(), String> {
    println!("cargo:rerun-if-changed=build.rs");
    let macos = std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "macos");
    if !macos || std::env::var_os("CARGO_FEATURE_RECOGNIZE").is_none() {
        return Ok(());
    }
    let out = std::process::Command::new("xcrun")
        .args(["clang", "--print-resource-dir"])
        .output()
        .map_err(|e| format!("xcrun clang --print-resource-dir: {e} (the Xcode command line tools are needed)"))?;
    if !out.status.success() {
        return Err(format!("xcrun clang --print-resource-dir failed: {}", String::from_utf8_lossy(&out.stderr)));
    }
    let lib = std::path::Path::new(String::from_utf8_lossy(&out.stdout).trim()).join("lib").join("darwin");
    if !lib.join("libclang_rt.osx.a").is_file() {
        return Err(format!("no libclang_rt.osx.a in {}", lib.display()));
    }
    println!("cargo:rustc-link-search=native={}", lib.display());
    println!("cargo:rustc-link-lib=static=clang_rt.osx");
    Ok(())
}
