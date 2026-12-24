//! The files that put a server on a host say what the server does. No container runs here: the files
//! are read.

use std::path::{Path, PathBuf};

use local_brain_server::door;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(file: &str) -> String {
    std::fs::read_to_string(root().join(file)).unwrap_or_else(|error| panic!("{file}: {error}"))
}

#[test]
fn everything_the_image_copies_exists_and_nothing_copied_is_left_out_of_the_build() {
    let ignored = read(".dockerignore");
    let ignored: Vec<_> = ignored.lines().filter(|line| !line.is_empty() && !line.starts_with('#')).collect();
    let mut copied = 0;
    for line in read("deploy/Dockerfile").lines().filter(|line| line.starts_with("COPY ")) {
        let mut parts: Vec<_> = line.split_whitespace().skip(1).collect();
        if parts.first().is_some_and(|first| first.starts_with("--from=")) {
            continue;
        }
        parts.pop();
        for source in parts {
            assert!(root().join(source).exists(), "{source} is copied and is not there");
            assert!(!ignored.iter().any(|rule| source == *rule || source.starts_with(&format!("{rule}/"))), "{source}");
            copied += 1;
        }
    }
    assert!(copied > 10, "{copied}");
}

#[test]
fn the_image_is_built_without_the_desk_and_starts_the_server_with_options_it_knows() {
    let image = read("deploy/Dockerfile");
    assert!(image.contains("-p local-brain-server --no-default-features --bin local-brain"));
    let command = image.lines().find_map(|line| line.strip_prefix("CMD ")).unwrap();
    let words: Vec<String> = serde_json::from_str(command).unwrap();
    assert_eq!(words[0], "server");
    let flags = door::flags(words[1..].iter().map(Into::into)).unwrap();
    assert_eq!(flags.data, Path::new("/data"));
    assert!(flags.host.is_unspecified() && flags.ui_dir.is_some());
    // Root hands the disk over and is given up.
    let start = read("deploy/local-brain.sh");
    assert!(start.contains("chown -R 10001:10001 /data") && start.contains("setpriv --reuid=10001"));
    assert!(image.contains("ENV HOME=/tmp PORT=8080"));
    assert!(read("deploy/Caddyfile").contains("reverse_proxy mercury:8080"));
}

/// Each host names the header that it sets itself, so that a visitor's own is not believed.
#[test]
fn every_host_file_names_its_header_keeps_one_copy_and_mounts_data() {
    let compose = read("deploy/compose.yaml");
    for line in ["read_only: true", "MERCURY_VISITOR_HEADER: x-forwarded-for", "- data:/data", "MERCURY_SECRET_KEY:"] {
        assert!(compose.contains(line), "{line}");
    }
    let render = read("deploy/render.yaml");
    for line in [
        "region: frankfurt", "numInstances: 1", "autoDeployTrigger: 'off'", "healthCheckPath: /healthz",
        "mountPath: /data", "sizeGB: 10", "generateValue: true", "value: cf-connecting-ip",
        "dockerfilePath: ./deploy/Dockerfile",
    ] {
        assert!(render.contains(line), "{line}");
    }
    let fly = read("deploy/fly.toml");
    for line in [
        "MERCURY_VISITOR_HEADER = \"fly-client-ip\"", "destination = \"/data\"", "auto_stop_machines = \"off\"",
        "min_machines_running = 1", "path = \"/healthz\"", "internal_port = 8080", "primary_region = \"yyz\"",
    ] {
        assert!(fly.contains(line), "{line}");
    }
    let script = read("deploy/fly.sh");
    assert!(script.contains("--ha=false") && script.contains("fly secrets import"));
}
