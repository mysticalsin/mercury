//! Where a crate lists its test files in `tests/all.rs`, Cargo no longer finds a new one by itself.

use std::fs;
use std::path::Path;

#[test]
fn every_test_file_belongs_to_a_program() {
    let mut missing = vec![];
    for package in fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("..")).unwrap().flatten() {
        let tests = package.path().join("tests");
        let Ok(list) = fs::read_to_string(tests.join("all.rs")) else { continue };
        let named = list + &fs::read_to_string(package.path().join("Cargo.toml")).unwrap();
        for entry in fs::read_dir(&tests).unwrap().flatten() {
            let name = entry.file_name().into_string().unwrap();
            let wanted = match name.strip_suffix(".rs") {
                Some("all") => continue,
                Some(file) => format!("\nmod {file};"),
                None if entry.path().join("main.rs").is_file() => format!("tests/{name}/main.rs\""),
                None => continue,
            };
            if !named.contains(&wanted) && !named.contains(&format!("\"tests/{name}\"")) {
                missing.push(entry.path());
            }
        }
    }
    assert!(missing.is_empty(), "not listed in all.rs, so these tests never run: {missing:#?}");
}
