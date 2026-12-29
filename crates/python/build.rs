//! Compiles the browser module first, so that the Python package can put it into every page it writes.

use std::path::PathBuf;
use std::process::Command;
use std::{env, fs};

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));
    let workspace = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo sets this")).join("../..");
    for input in ["crates/core", "crates/browser", "Cargo.toml", "Cargo.lock"] {
        println!("cargo::rerun-if-changed={}", workspace.join(input).display());
    }
    // People share the pages, so the module inside must not name the folders of the computer that built it. The profile
    // setting trim-paths does the same, but only from Rust 1.101 on.
    let mut flags = vec!["-Ctarget-feature=+simd128".to_string()];
    for (variable, name) in [("USERPROFILE", "~"), ("HOME", "~"), ("CARGO_HOME", "/cargo")] {
        println!("cargo::rerun-if-env-changed={variable}");
        if let Some(folder) = env::var(variable).ok().filter(|folder| !folder.is_empty()) {
            flags.push(format!("--remap-path-prefix={folder}={name}"));
        }
    }
    // Its own target folder: the running build holds the lock on the usual one. Debug and release builds share it.
    let target = workspace.join("target/browser");
    let status = Command::new(env::var_os("CARGO").expect("Cargo sets CARGO"))
        .current_dir(&workspace)
        .args(["build", "--release", "--locked", "--package", "claimgraph-browser"])
        .args(["--target", "wasm32-unknown-unknown", "--target-dir"])
        .arg(&target)
        // Replaces settings meant for the Python build. Every current browser can calculate two numbers at once.
        .env_remove("RUSTFLAGS")
        .env("CARGO_ENCODED_RUSTFLAGS", flags.join("\u{1f}"))
        .status()
        .expect("cargo should start");
    assert!(
        status.success(),
        "the browser module did not compile; run: rustup target add wasm32-unknown-unknown"
    );
    let module = target.join("wasm32-unknown-unknown/release/claimgraph_browser.wasm");
    fs::copy(module, out.join("browser.wasm")).expect("the browser module should be copied");
}
