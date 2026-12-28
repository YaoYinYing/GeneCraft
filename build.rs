//! Build script: embeds the bundled reagent catalog packages listed in `assets/reagents/index.json`.
//!
//! The generated file `$OUT_DIR/reagent_packages.rs` defines a slice of
//! `(provider id, relative file, sha256, JSON text)`. Adding or removing a manufacturer package is
//! a change to the data directory and its index only — no Rust source changes.

#[path = "src/json.rs"]
#[allow(dead_code)]
mod json;

use std::fmt::Write as _;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/json.rs");
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".to_string()));
    let dir = root.join("assets").join("reagents");
    println!("cargo:rerun-if-changed={}", dir.display());
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap_or_else(|_| ".".to_string()));
    let index_path = dir.join("index.json");
    let mut out = String::from("&[\n");
    match std::fs::read_to_string(&index_path) {
        Err(_) => {
            // No package directory (for example a minimal source checkout): ship an empty list.
        }
        Ok(text) => {
            let index = json::parse_json(&text).unwrap_or_else(|e| panic!("assets/reagents/index.json: {}", e));
            for p in index.get("packages").and_then(|v| v.as_arr()).unwrap_or(&[]) {
                let id = p.get("id").and_then(|v| v.as_str()).unwrap_or_else(|| panic!("index.json: a package entry has no id")).to_string();
                let file = p.get("file").and_then(|v| v.as_str()).unwrap_or_else(|| panic!("index.json: package {} has no file", id)).to_string();
                let sha = p.get("sha256").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let abs = dir.join(&file);
                println!("cargo:rerun-if-changed={}", abs.display());
                writeln!(out, "    ({:?}, {:?}, {:?}, include_str!({:?})),", id, file, sha, abs.display().to_string()).unwrap();
            }
        }
    }
    out.push_str("]\n");
    std::fs::write(out_dir.join("reagent_packages.rs"), out).expect("write reagent_packages.rs");
}
