//! Records which source and which settings an engine was built from. Every experiment stores this,
//! so that a result can be traced to the code that produced it.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};

fn collect(folder: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).expect("a source folder").flatten() {
        let path = entry.path();
        if path.is_dir() { collect(&path, out) } else { out.push(path) }
    }
}

fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let mut files = vec![root.join("Cargo.toml"), root.join("../../Cargo.lock")];
    collect(&root.join("src"), &mut files);
    let mut named: Vec<(String, PathBuf)> = files
        .into_iter()
        .map(|f| {
            let name = f.strip_prefix(&root).unwrap_or(&f).to_string_lossy().replace('\\', "/");
            (name, f)
        })
        .collect();
    named.sort();
    let mut h = Sha256::new();
    for (name, file) in named {
        // Git may write other line endings on Windows. The code is the same.
        let text: Vec<u8> =
            fs::read(&file).unwrap_or_default().into_iter().filter(|b| *b != b'\r').collect();
        h.update((name.len() as u64).to_le_bytes());
        h.update(name);
        h.update((text.len() as u64).to_le_bytes());
        h.update(text);
    }
    let source: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    let compiler = Command::new(env::var("RUSTC").expect("set by cargo"))
        .arg("--version")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .unwrap_or_default();
    let features = env::var("CARGO_CFG_TARGET_FEATURE").unwrap_or_default();
    let set = |name: &str, value: &str| println!("cargo::rustc-env={name}={}", value.trim());
    set("EDGE_SOURCE", &source);
    set("EDGE_COMPILER", &compiler);
    set("EDGE_TARGET", &env::var("TARGET").unwrap_or_default());
    set("EDGE_PROFILE", &env::var("PROFILE").unwrap_or_default());
    set("EDGE_FEATURES", &features);
    println!("cargo::rerun-if-changed=src");
    println!("cargo::rerun-if-changed=Cargo.toml");
    println!("cargo::rerun-if-changed=../../Cargo.lock");
    // Set by CI. A commit cannot contain its own number, so local builds leave it out.
    println!("cargo::rerun-if-env-changed=EDGE_COMMIT");
}
