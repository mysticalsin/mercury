//! Every path of the server's routers has a line in the table of the door, and the table names
//! nothing else. The sources are read, so a new route cannot be forgotten.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use local_brain_server::door::rules::{FRESH_ACTIONS, RULES, Who};

/// The sources of this server without the door's own calls and without tests.
fn sources(folder: &Path, found: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            if name != "door" && name != "tests" {
                sources(&path, found);
            }
        } else if name.ends_with(".rs") && name != "tests.rs" && !name.ends_with("_tests.rs") {
            let text = std::fs::read_to_string(&path).unwrap();
            // A module of tests written out here stands at the end of its file.
            let written_out = |at: &usize| text[*at..].lines().nth(1).is_some_and(|line| line.ends_with('{'));
            let end = text.match_indices("#[cfg(test)]\nmod ").map(|(at, _)| at).find(written_out);
            found.push((path.display().to_string(), text[..end.unwrap_or(text.len())].to_string()));
        }
    }
}

fn routed() -> BTreeMap<String, String> {
    let mut files = Vec::new();
    sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
    let mut paths = BTreeMap::new();
    for (file, code) in files {
        // Other ways of adding routes would slip past this test.
        for other in [".nest(", ".nest_service(", ".route_service("] {
            assert!(!code.contains(other), "{file} uses {other}, which this test does not read");
        }
        for after in code.split(".route(").skip(1) {
            if let Some(path) = after.trim_start().strip_prefix('"') {
                paths.insert(path.split('"').next().unwrap().to_string(), file.clone());
            }
        }
    }
    assert!(paths.len() > 200, "only {} routes were found", paths.len());
    paths
}

#[test]
fn every_route_of_the_server_has_a_rule() {
    let listed: BTreeSet<&str> = RULES.iter().map(|rule| rule.path).collect();
    let missing: Vec<_> = routed().into_iter().filter(|(path, _)| !listed.contains(path.as_str())).collect();
    assert!(missing.is_empty(), "no rule in door/rules.rs for: {missing:#?}");
}

#[test]
fn the_table_names_no_path_that_no_router_has() {
    let routed = routed();
    let gone: Vec<_> = RULES.iter().map(|rule| rule.path).filter(|path| !routed.contains_key(*path)).collect();
    assert!(gone.is_empty(), "rules for paths that no longer exist: {gone:#?}");
}

#[test]
fn no_path_is_listed_twice() {
    let mut seen = BTreeSet::new();
    let twice: Vec<_> = RULES.iter().map(|rule| rule.path).filter(|path| !seen.insert(*path)).collect();
    assert!(!RULES.is_empty() && twice.is_empty(), "listed twice: {twice:#?}");
}

/// The lines that the design names, so that loosening one is seen.
#[test]
fn what_touches_the_machine_is_never_and_company_settings_are_the_owners() {
    let rule = |path: &str| RULES.iter().find(|rule| rule.path == path).unwrap_or_else(|| panic!("{path}"));
    let machine = [
        "/api/vault/switch", "/api/computer", "/api/w/{wid}/folder-files", "/api/w/{wid}/local-tools",
        "/api/connections/program", "/api/model-setup/program", "/api/model-setup/programs", "/api/hover/ask",
        "/api/talk/start", "/api/voice/transcribe", "/api/coding-chats/read", "/api/connect/install",
        "/api/connectors/{id}/sync", "/api/diagnostics", "/api/identity", "/api/backups", "/api/backups/restore",
        "/api/backups/cancel",
    ];
    for path in machine {
        assert_eq!((rule(path).read, rule(path).write), (Who::Never, Who::Never), "{path}");
    }
    let company = [
        "/api/model-setup/key", "/api/model-setup/remove", "/api/connect/llm", "/api/privacy",
        "/api/oauth/apps", "/api/onboarding/complete",
    ];
    for path in company {
        assert_eq!(rule(path).write, Who::Owner, "{path}");
    }
    // Besides the door's own calls, only these are asked without a sign-in. An AI tool has no sign-in:
    // the door looks up whose key it sends.
    let open = RULES.iter().filter(|rule| rule.read == Who::Anyone || rule.write == Who::Anyone);
    let open: Vec<_> = open.map(|rule| (rule.path, rule.read, rule.write)).collect();
    let expected = [("/api/hooks/{id}", Who::Never, Who::Anyone), ("/p/{token}", Who::Anyone, Who::Never), ("/mcp", Who::Never, Who::Anyone)];
    assert_eq!(open, expected);
}

#[test]
fn the_steps_that_need_a_fresh_sign_in_are_real_actions() {
    let module = |file: &str| std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(file)).unwrap();
    let workspaces = module("../crew-core/src/workspaces.rs") + &module("../crew-core/src/public_links.rs");
    for op in FRESH_ACTIONS {
        assert!(workspaces.contains(&format!("name: \"{op}\"")), "{op}");
    }
    // What the Mac asks a proof of identity for.
    for op in ["workspace.delete", "people.role", "people.remove", "people.invite"] {
        assert!(FRESH_ACTIONS.contains(&op), "{op}");
    }
}

/// Everything the Mac asks a proof of identity for, a change or a download, needs a fresh sign-in on
/// a server, or is closed there.
#[test]
fn what_the_mac_asks_proof_for_is_not_open_to_an_old_sign_in() {
    let source = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/crew/identity.rs")).unwrap();
    let body = source.split("fn sensitive(").nth(1).unwrap().split("_ => return None").next().unwrap();
    let mut arms: Vec<&str> = body.split("=>").collect();
    arms.pop();
    let (mut checked, mut open) = (0, Vec::new());
    for arm in arms {
        let read = arm.contains("if read");
        for pattern in arm.split("[\"\"").skip(1) {
            let parts: Vec<&str> = pattern.split(']').next().unwrap().split(',').skip(1).map(str::trim).collect();
            if let ["\"api\"", "\"w\"", "_", "\"action\"", op] = parts[..] {
                checked += 1;
                if !FRESH_ACTIONS.contains(&op.trim_matches('"')) {
                    open.push(op.to_string());
                }
                continue;
            }
            for rule in RULES {
                let segments: Vec<&str> = rule.path.split('/').skip(1).collect();
                let same = segments.len() == parts.len()
                    && segments.iter().zip(&parts).all(|(segment, part)| match *part {
                        "_" => segment.starts_with('{'),
                        literal => literal.trim_matches('"') == *segment,
                    });
                if !same {
                    continue;
                }
                checked += 1;
                let closed = if read { rule.read == Who::Never || rule.fresh_read } else { rule.write == Who::Never || rule.fresh };
                if !closed {
                    open.push(rule.path.to_string());
                }
            }
        }
    }
    assert!(checked > 15, "only {checked} steps were found in identity.rs");
    assert!(open.is_empty(), "open without a fresh sign-in: {open:#?}");
}
