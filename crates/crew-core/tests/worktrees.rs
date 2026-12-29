//! Integration tests for pure-Rust parallel git worktrees, diff parsing, revert/commit,
//! containment/flag-injection hardening, and streaming command runner.

use std::path::Path;
use std::process::Command;

use crew_core::worktrees::{
    WorktreeTerminalManager, commit_worktree, create_worktree, diff_worktree, list_worktrees, remove_worktree,
    revert_file, validate_branch_name,
};

fn init_temp_repo(root: &Path) {
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("README.md"), "# Demo Repo\nLine two\n").unwrap();
    std::fs::write(root.join("src/lib.rs"), "pub fn version() -> u32 {\n    1\n}\n").unwrap();
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .args(args)
            .current_dir(root)
            .env("GIT_AUTHOR_NAME", "Mercury Test")
            .env("GIT_AUTHOR_EMAIL", "test@mercury.invalid")
            .env("GIT_COMMITTER_NAME", "Mercury Test")
            .env("GIT_COMMITTER_EMAIL", "test@mercury.invalid")
            .output()
            .expect("git");
        assert!(out.status.success(), "git {:?} failed: {}", args, String::from_utf8_lossy(&out.stderr));
    };
    git(&["init", "-b", "main"]);
    git(&["config", "user.name", "Mercury Test"]);
    git(&["config", "user.email", "test@mercury.invalid"]);
    git(&["add", "."]);
    git(&["commit", "-m", "initial commit"]);
}

#[test]
fn worktree_full_lifecycle_create_edit_diff_revert_commit_and_remove() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_temp_repo(&repo);

    // 1. Create isolated worktree with Hindsight context injected cleanly (git-excluded).
    let wt = create_worktree(
        &repo,
        "feat/hindsight-cache",
        Some("main"),
        Some("<mercury_context>Use SQLite WAL.</mercury_context>"),
    )
    .expect("create_worktree");
    assert_eq!(wt.branch, "feat/hindsight-cache");
    assert!(wt.is_managed);
    assert!(wt.has_context_file);
    assert!(Path::new(&wt.path).join(".mercury-context.md").is_file());

    // Both main repo and worktree must be git-clean immediately after creation (.mercury-context.md excluded).
    let clean_diff = diff_worktree(Path::new(&wt.path)).unwrap();
    assert_eq!(clean_diff.total_files, 0, "context file should be excluded from git diff: {clean_diff:?}");

    let listed = list_worktrees(&repo).unwrap();
    assert_eq!(listed.len(), 2);
    assert!(listed.iter().any(|w| w.branch == "feat/hindsight-cache" && w.is_managed));

    // 2. Edit a tracked file and create a new untracked file in the isolated worktree.
    let wt_path = Path::new(&wt.path);
    std::fs::write(wt_path.join("src/lib.rs"), "pub fn version() -> u32 {\n    2\n}\n").unwrap();
    std::fs::write(wt_path.join("src/extra.rs"), "pub fn extra() -> bool {\n    true\n}\n").unwrap();

    // 3. Diff parses structured DiffFile + DiffHunk with old/new line numbers for both files.
    let diff = diff_worktree(wt_path).unwrap();
    assert_eq!(diff.total_files, 2, "expected 2 changed files: {diff:?}");
    let lib_file = diff.files.iter().find(|f| f.path == "src/lib.rs").expect("src/lib.rs diff");
    assert_eq!(lib_file.status, "modified");
    assert_eq!(lib_file.additions, 1);
    assert_eq!(lib_file.deletions, 1);
    assert!(!lib_file.hunks.is_empty());
    assert!(lib_file.hunks[0].lines.iter().any(|l| l.kind == "add" && l.text.contains("2") && l.new_line == Some(2)));
    assert!(lib_file.hunks[0].lines.iter().any(|l| l.kind == "del" && l.text.contains("1") && l.old_line == Some(2)));

    let extra_file = diff.files.iter().find(|f| f.path == "src/extra.rs").expect("src/extra.rs diff");
    assert_eq!(extra_file.status, "untracked");
    assert_eq!(extra_file.additions, 3);

    // 4. Revert tracked file (src/lib.rs) and verify only untracked src/extra.rs remains.
    revert_file(wt_path, "src/lib.rs").unwrap();
    let after_revert = diff_worktree(wt_path).unwrap();
    assert_eq!(after_revert.total_files, 1);
    assert_eq!(after_revert.files[0].path, "src/extra.rs");
    assert!(std::fs::read_to_string(wt_path.join("src/lib.rs")).unwrap().contains("1"));

    // 5. Commit src/extra.rs on isolated branch -> main branch stays untouched!
    let receipt = commit_worktree(wt_path, "feat: add extra helper", &["src/extra.rs".into()]).unwrap();
    assert!(!receipt.sha.is_empty());
    assert_eq!(receipt.branch, "feat/hindsight-cache");
    assert!(!repo.join("src/extra.rs").exists(), "main worktree must remain untouched");
    assert_eq!(diff_worktree(wt_path).unwrap().total_files, 0);

    // 6. Remove isolated worktree cleanly.
    remove_worktree(&repo, wt_path, false).unwrap();
    assert!(!wt_path.exists());
    assert_eq!(list_worktrees(&repo).unwrap().len(), 1);
}

#[test]
fn worktree_rejects_flag_injection_path_traversal_and_foreign_removal() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    let foreign = dir.path().join("foreign");
    std::fs::create_dir_all(&foreign).unwrap();
    init_temp_repo(&repo);

    // Flag injection & bad branch names rejected.
    for bad in ["-c", "--force", "..", "a..b", "foo;rm -rf /", "a/../../escape", "bad.lock", ""] {
        assert!(validate_branch_name(bad).is_err(), "expected invalid branch: {bad}");
        assert!(create_worktree(&repo, bad, Some("main"), None).is_err(), "create should reject {bad}");
    }
    assert!(create_worktree(&repo, "valid-branch", Some("-c"), None).is_err(), "base_ref flag injection must fail");

    let wt = create_worktree(&repo, "safe-branch", Some("main"), None).unwrap();
    let wt_path = Path::new(&wt.path);

    // Path traversal on revert/commit rejected.
    assert!(revert_file(wt_path, "../README.md").is_err());
    assert!(revert_file(wt_path, "/etc/passwd").is_err());
    assert!(revert_file(wt_path, "-f").is_err());
    assert!(commit_worktree(wt_path, "bad", &["../escape".into()]).is_err());

    // Foreign path or repo root removal strictly rejected.
    assert!(remove_worktree(&repo, &repo, true).is_err(), "must refuse removing main repo root");
    assert!(remove_worktree(&repo, &foreign, true).is_err(), "must refuse removing foreign dir");
    assert!(
        remove_worktree(&repo, &repo.join(".mercury-worktrees"), true).is_err(),
        "must refuse removing container dir itself"
    );

    // Clean up valid worktree.
    remove_worktree(&repo, wt_path, true).unwrap();
}

#[tokio::test]
async fn worktree_terminal_manager_runs_allowlisted_command_streams_logs_and_blocks_disallowed() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_temp_repo(&repo);
    let wt = create_worktree(&repo, "term-test", Some("main"), None).unwrap();
    let mgr = WorktreeTerminalManager::new();

    // Arbitrary shell invocation MUST be rejected.
    assert!(
        mgr.start(&wt.id, Path::new(&wt.path), "sh", &["-c".into(), "echo hi".into()]).await.is_err(),
        "sh must not be allowlisted"
    );

    // Allowlisted `git status --short` succeeds and records stdout/status cleanly.
    mgr.start(&wt.id, Path::new(&wt.path), "git", &["rev-parse".into(), "--abbrev-ref".into(), "HEAD".into()])
        .await
        .expect("start allowlisted git");
    for _ in 0..50 {
        let snap = mgr.snapshot(&wt.id);
        if !snap.running {
            assert_eq!(snap.exit_code, Some(0), "git failed: {snap:?}");
            assert!(
                snap.lines.iter().any(|l| l.text.contains("term-test")),
                "expected branch in terminal output: {snap:?}"
            );
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("terminal command timed out");
}

#[tokio::test]
async fn worktree_blocks_git_metadata_pathspec_magic_cloud_cli_policy_and_preserves_dash_diff_lines() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_temp_repo(&repo);
    let wt = create_worktree(&repo, "harden-test", Some("main"), Some("ctx")).unwrap();
    let wt_path = Path::new(&wt.path);

    // .git metadata, .mercury-worktrees, .mercury-context.md, and git pathspec magic MUST be rejected.
    for bad in [".git", ".git/config", ".mercury-worktrees/x", ".mercury-context.md", ":(glob)*", ":(top,glob)**"] {
        assert!(revert_file(wt_path, bad).is_err(), "revert_file must reject {bad}");
    }

    // Fail-closed terminal start (allow_cloud_cli = false) refuses cloud CLIs with 403.
    let mgr = WorktreeTerminalManager::new();
    for cli in ["claude", "codex", "gemini", "opencode"] {
        let err = mgr.start(&wt.id, wt_path, cli, &["-p".into(), "hi".into()]).await.unwrap_err();
        assert_eq!(err.status, 403, "expected 403 for cloud CLI {cli} under on-device-only default");
    }

    // Newly staged (uncommitted) file reverts cleanly (unstaged + removed).
    let staged_new = wt_path.join("newly_staged.sql");
    std::fs::write(&staged_new, "-- old sql comment\nSELECT 1;\n").unwrap();
    Command::new("git").args(["add", "newly_staged.sql"]).current_dir(wt_path).output().unwrap();
    revert_file(wt_path, "newly_staged.sql").expect("revert newly staged file");
    assert!(!staged_new.exists(), "newly staged file should be removed on revert");

    // Unified diff preserves deleted `-- ` lines and added `++ ` lines with accurate counts.
    let readme = wt_path.join("README.md");
    std::fs::write(&readme, "--- divider\n-- sql comment\nkeep\n").unwrap();
    commit_worktree(wt_path, "seed dashes", &["README.md".into()]).unwrap();
    std::fs::write(&readme, "+++ heading\n++ increment\nkeep\n").unwrap();
    let diff = diff_worktree(wt_path).unwrap();
    let rf = diff.files.iter().find(|f| f.path == "README.md").expect("README diff");
    assert_eq!(rf.deletions, 2, "must not drop --- / -- deleted lines: {rf:?}");
    assert_eq!(rf.additions, 2, "must not drop +++ / ++ added lines: {rf:?}");
    let texts: Vec<&str> = rf.hunks[0].lines.iter().map(|l| l.text.as_str()).collect();
    assert!(texts.contains(&"--- divider"));
    assert!(texts.contains(&"-- sql comment"));
    assert!(texts.contains(&"+++ heading"));
    assert!(texts.contains(&"++ increment"));
}
