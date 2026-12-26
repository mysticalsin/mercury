//! Static Architecture, Security Boundary, and Dependency-DAG Enforcement Gate.
//!
//! Runs on every `cargo test` to guarantee agents and contributors can never regress:
//! 1. `#![forbid(unsafe_code)]` on every core Rust crate (`macos-bridge` is the sole FFI boundary).
//! 2. Crate dependency DAG (lower-layer crates never depend upward on HTTP/server layers).
//! 3. Zero unguarded `reqwest::Client::new()` or raw `reqwest::Client::builder()` outside the
//!    explicit SSRF-guard (`crates/guard/src/net.rs`) and documented loopback/local adapters.
//! 4. Zero wildcard CORS (`CorsLayer::allow_origin(Any)`) across Rust crates.
//! 5. Zero wildcard `postMessage(..., "*")` across Rust and desktop TypeScript/JavaScript.

use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

fn collect_files(root: &Path, exts: &[&str], out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(root) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if matches!(name_str.as_ref(), "target" | "node_modules" | "dist" | ".git") {
            continue;
        }
        if path.is_dir() {
            collect_files(&path, exts, out);
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str())
            && exts.contains(&ext)
        {
            out.push(path);
        }
    }
}

#[test]
fn every_core_crate_forbids_unsafe_code() {
    let root = repo_root();
    let strict_forbid = [
        "crates/guard/src/lib.rs",
        "crates/orbs-runtime/src/lib.rs",
        "crates/mcp-server/src/lib.rs",
        "crates/crew-core/src/lib.rs",
        "crates/agent-engine/src/lib.rs",
        "crates/app-directory/src/lib.rs",
        "crates/voice/src/lib.rs",
        "crates/local-brain-server/src/lib.rs",
    ];
    for rel in strict_forbid {
        let full = root.join(rel);
        let src = fs::read_to_string(&full).unwrap_or_else(|e| panic!("missing {rel}: {e}"));
        assert!(
            src.contains("#![forbid(unsafe_code)]"),
            "{rel} MUST declare #![forbid(unsafe_code)] (only macos-bridge may isolate native FFI)"
        );
    }
    // workspace-core uses #![deny(unsafe_code)] with exactly ONE audited exception:
    // the memory-bounding GlobalAlloc in `reading/memory.rs` for the out-of-process document reader.
    let ws_lib = fs::read_to_string(root.join("crates/workspace-core/src/lib.rs")).unwrap();
    assert!(
        ws_lib.contains("#![deny(unsafe_code)]") || ws_lib.contains("#![forbid(unsafe_code)]"),
        "crates/workspace-core/src/lib.rs MUST deny or forbid unsafe_code"
    );
    let mut ws_files = Vec::new();
    collect_files(&root.join("crates/workspace-core/src"), &["rs"], &mut ws_files);
    for path in ws_files {
        let rel = path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        if rel == "crates/workspace-core/src/reading/memory.rs" {
            continue;
        }
        let src = fs::read_to_string(&path).unwrap();
        assert!(
            !src.contains("allow(unsafe_code)") && !src.contains("unsafe fn") && !src.contains("unsafe impl") && !src.contains("unsafe {"),
            "Unexpected unsafe code outside audited reading/memory.rs in {rel}"
        );
    }
}

#[test]
fn crate_dependency_dag_forbids_upward_edges() {
    let root = repo_root();
    let forbidden: &[(&str, &[&str])] = &[
        ("crates/workspace-core/Cargo.toml", &["guard", "crew-core", "local-brain-server", "mcp-server", "agent-engine", "app-directory"]),
        ("crates/guard/Cargo.toml", &["crew-core", "local-brain-server", "mcp-server", "agent-engine", "app-directory", "orbs-runtime"]),
        ("crates/orbs-runtime/Cargo.toml", &["crew-core", "local-brain-server"]),
        ("crates/mcp-server/Cargo.toml", &["local-brain-server"]),
        ("crates/agent-engine/Cargo.toml", &["local-brain-server", "crew-core"]),
        ("crates/app-directory/Cargo.toml", &["local-brain-server", "crew-core"]),
        ("crates/crew-core/Cargo.toml", &["local-brain-server"]),
    ];

    for (manifest, banned_deps) in forbidden {
        let content = fs::read_to_string(root.join(manifest)).unwrap();
        let deps_section = content
            .split("[dependencies]")
            .nth(1)
            .unwrap_or("")
            .split("[dev-dependencies]")
            .next()
            .unwrap_or("");
        for banned in *banned_deps {
            let pattern_eq = format!("{banned} =");
            let pattern_ws = format!("{banned}.workspace");
            assert!(
                !deps_section.contains(&pattern_eq) && !deps_section.contains(&pattern_ws),
                "Architecture DAG violation: {manifest} must NOT depend on `{banned}`"
            );
        }
    }
}

#[test]
fn no_unguarded_reqwest_client_construction_in_production_src() {
    let root = repo_root();
    let mut rs_files = Vec::new();
    collect_files(&root.join("crates"), &["rs"], &mut rs_files);

    // Strictly audited files permitted to build a reqwest::Client:
    // - guard/src/net.rs: canonical SSRF-validated outbound HTTP builder
    // - crew-core/src/model_status.rs: local-only loopback Ollama/LM Studio probe
    // - voice/src/models.rs: pinned Whisper model downloader
    // - hover/src-rust/src/{bridge,doctor}.rs: loopback-only macOS tray companion
    let builder_allowlist = [
        "crates/guard/src/net.rs",
        "crates/crew-core/src/model_status.rs",
        "crates/voice/src/models.rs",
        "crates/hover/src-rust/src/bridge.rs",
        "crates/hover/src-rust/src/doctor.rs",
    ];

    let mut violations = Vec::new();
    for path in rs_files {
        let rel = path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        // Only check production `src/` files (skip `tests/`, `examples/`, and `src/tests.rs`).
        if !rel.contains("/src/") || rel.ends_with("/tests.rs") || rel.ends_with("_tests.rs") {
            continue;
        }
        let src = fs::read_to_string(&path).unwrap();
        // Strip #[cfg(test)] / #[cfg(all(test, ...))] tail so unit tests inside src files don't trigger false positives.
        let prod = src
            .split("#[cfg(test)]")
            .next()
            .unwrap_or(&src)
            .split("#[cfg(all(test,")
            .next()
            .unwrap_or(&src);
        if prod.contains("reqwest::Client::new(") {
            violations.push(format!("{rel}: forbidden unguarded reqwest::Client::new()"));
        }
        if prod.contains("reqwest::Client::builder(") && !builder_allowlist.contains(&rel.as_str()) {
            violations.push(format!(
                "{rel}: forbidden raw reqwest::Client::builder() — use guard::net SSRF-guarded builder"
            ));
        }
    }
    assert!(
        violations.is_empty(),
        "SSRF architecture boundary violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn zero_wildcard_cors_or_wildcard_postmessage_anywhere() {
    let root = repo_root();
    let mut files = Vec::new();
    collect_files(&root.join("crates"), &["rs"], &mut files);
    collect_files(&root.join("apps/desktop/src"), &["ts", "tsx", "js", "jsx"], &mut files);

    let mut violations = Vec::new();
    for path in files {
        let rel = path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        if rel.ends_with("architecture_boundaries.rs") || rel.contains("/test/") || rel.ends_with(".test.ts") || rel.ends_with(".test.tsx") {
            continue;
        }
        let src = fs::read_to_string(&path).unwrap();
        if src.contains("allow_origin(Any)") {
            violations.push(format!("{rel}: forbidden wildcard CorsLayer::allow_origin(Any)"));
        }
        for (idx, line) in src.lines().enumerate() {
            if line.contains("postMessage(") && (line.contains("\"*\"") || line.contains("'*'")) {
                violations.push(format!(
                    "{rel}:{}: forbidden wildcard postMessage targetOrigin '*'",
                    idx + 1
                ));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "Origin security invariant violations:\n{}",
        violations.join("\n")
    );
}
