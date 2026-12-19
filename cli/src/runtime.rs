//! Locates the ONNX Runtime library that ships beside this executable.
//!
//! The released CLI does not link ONNX Runtime at build time: every target
//! resolves the same library name at run time, which keeps one build recipe for
//! macOS and Windows and lets the component update the runtime with the CLI.

use std::path::PathBuf;

/// Bundled ONNX Runtime version. `cli/onnxruntime.json` pins the same value and
/// the release scripts verify both agree before shipping.
pub const VERSION: &str = "1.31.1";

/// The library name `ort` loads when `ORT_DYLIB_PATH` is unset.
const LIBRARY: &str = if cfg!(target_os = "windows") {
    "onnxruntime.dll"
} else if cfg!(target_os = "macos") {
    "libonnxruntime.dylib"
} else {
    "libonnxruntime.so"
};

fn candidates() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(directory) = std::env::current_exe()
        .ok()
        .and_then(|executable| executable.parent().map(PathBuf::from))
    {
        paths.push(directory.join(LIBRARY));
    }
    paths
}

/// Points `ort` at the adjacent runtime library unless the caller overrode it.
pub fn prepare() {
    if std::env::var_os("ORT_DYLIB_PATH").is_some_and(|value| !value.is_empty()) {
        return;
    }
    if let Some(path) = candidates().into_iter().find(|path| path.is_file()) {
        std::env::set_var("ORT_DYLIB_PATH", path);
    }
}
