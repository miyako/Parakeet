//! Link helper for the macOS build.
//!
//! The bundled ONNX Runtime static archive is built by Apple's toolchain and
//! references `___isPlatformVersionAtLeast`, the availability shim that lives in
//! Apple's compiler runtime rather than in libSystem. Rust links its own
//! compiler builtins, so the shim has to be added explicitly or the link fails
//! with "Undefined symbols for architecture arm64".

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let Some(runtime) = compiler_runtime() else {
        println!(
            "cargo:warning=Apple's libclang_rt.osx.a was not found; linking will fail if the ONNX Runtime archive needs the availability shim"
        );
        return;
    };
    let directory = runtime.parent().expect("the runtime archive has a parent directory");
    println!("cargo:rustc-link-search=native={}", directory.display());
    println!("cargo:rustc-link-lib=static=clang_rt.osx");
}

/// `/Applications/Xcode.app/.../usr/lib/clang/<version>/lib/darwin/libclang_rt.osx.a`
fn compiler_runtime() -> Option<PathBuf> {
    let clang = Command::new("xcrun")
        .args(["--find", "clang"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())?;
    // .../usr/bin/clang -> .../usr/lib/clang
    let prefix = PathBuf::from(clang).parent()?.parent()?.join("lib").join("clang");
    let mut candidates: Vec<PathBuf> = std::fs::read_dir(&prefix)
        .ok()?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path().join("lib").join("darwin").join("libclang_rt.osx.a"))
        .filter(|candidate| candidate.is_file())
        .collect();
    candidates.sort();
    candidates.pop()
}
