//! The search model carried in the app: found without a download, checked against its checksums, and used only
//! after the person agrees. Its own test program, because the carried folder and the state folder belong to the process.

use std::path::{Path, PathBuf};

use workspace_core::embed;

fn copy_model(from: &Path, to: &Path) {
    std::fs::create_dir_all(to.join(embed::MODEL.name)).unwrap();
    for file in embed::MODEL.files {
        std::fs::copy(
            from.join(embed::MODEL.name).join(file.name),
            to.join(embed::MODEL.name).join(file.name),
        )
        .unwrap();
    }
}

#[test]
fn the_carried_search_model_is_used_only_after_the_person_agrees() {
    // The files the release build fetches, checked by the same script. Without them the test fails, it is not skipped.
    let fetched = std::env::var_os("MERCURY_BUNDLED_MODELS_FOR_TESTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let into = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("bundled-models");
            let script = concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../scripts/bundle_models.py"
            );
            let done = std::process::Command::new("python3")
                .arg(script)
                .arg("--into")
                .arg(&into)
                .status();
            assert!(
                done.is_ok_and(|s| s.success()),
                "scripts/bundle_models.py could not fetch the pinned models"
            );
            into
        });
    let state = tempfile::tempdir().unwrap();
    // SAFETY: this program runs only this test, and the variable is set before any other thread starts.
    unsafe { std::env::set_var("MERCURY_STATE_DIR", state.path()) };
    let carried = tempfile::tempdir().unwrap();
    copy_model(&fetched, carried.path());
    embed::use_bundled_models(carried.path().to_path_buf());

    assert!(
        embed::bundled_dir().is_some(),
        "the carried model is found and matches its checksums"
    );
    assert!(
        embed::installed().is_none(),
        "carrying it is not the person's agreement"
    );

    embed::agree_to_bundled().unwrap();
    let model = embed::installed().expect("agreed, so the carried model is used");
    assert!(model.encode("meeting notes").is_some());
    assert!(
        !embed::model_dir().exists(),
        "nothing was downloaded or copied"
    );

    embed::remove().unwrap();
    assert!(
        embed::installed().is_none(),
        "removing it withdraws the agreement"
    );
    assert!(embed::bundled_dir().is_some(), "the file in the app stays");

    embed::agree_to_bundled().unwrap();
    assert!(embed::installed().is_some());

    // A changed file is not used, even after agreement.
    embed::remove().unwrap();
    let table = carried
        .path()
        .join(embed::MODEL.name)
        .join("model.safetensors");
    let mut content = std::fs::read(&table).unwrap();
    let middle = content.len() / 2;
    content[middle] ^= 1;
    std::fs::write(&table, content).unwrap();
    assert!(
        embed::bundled_dir().is_none(),
        "a changed file fails its checksum"
    );
    assert!(embed::agree_to_bundled().is_err());
    assert!(embed::installed().is_none());
}
