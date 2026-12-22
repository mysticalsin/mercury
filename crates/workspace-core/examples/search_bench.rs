//! Measures search over 10,000 notes, by words alone and with the search model.
//!
//! cargo run --release -p workspace-core --example search_bench [folder with the model files]

use std::time::Instant;

use workspace_core::embed::{MODEL, Model, install, remove, similarity};
use workspace_core::{WorkspaceVault, atomic_write};

const NOTES: usize = 10_000;
const QUERIES: &[&str] = &["harbour", "renewal date for the harbour contract", "the", "budget review", "who owns the lantern project", "number 4821", "plan", "ask about paint and timber"];

/// Words drawn so that a few are very common and most are rare, as in real text.
struct Words(u64);

impl Words {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }

    fn word(&mut self) -> String {
        const COMMON: &[&str] = &["the", "and", "for", "plan", "budget", "review", "date", "team", "contract", "harbour", "renewal", "project", "lantern", "timber", "paint", "owner"];
        let r = self.next() as f64 / (1u64 << 31) as f64;
        match (r * r * r * 20_000.0) as usize {
            i if i < COMMON.len() => COMMON[i].into(),
            i => format!("w{i}"),
        }
    }
}

fn measure(vault: &WorkspaceVault, label: &str) {
    let mut times = Vec::new();
    for round in 0..60 {
        for query in QUERIES {
            let started = Instant::now();
            let found = vault.search_all(query, 20);
            let took = started.elapsed().as_secs_f64() * 1000.0;
            if round > 4 {
                times.push(took);
            }
            assert!(!found.results.is_empty(), "{query}");
        }
    }
    times.sort_by(f64::total_cmp);
    let at = |p: f64| times[((times.len() - 1) as f64 * p) as usize];
    println!("{label}: {} searches, median {:.3} ms, 95th {:.3} ms, slowest {:.3} ms", times.len(), at(0.5), at(0.95), at(1.0));
    for query in QUERIES {
        let mut own: Vec<f64> = (0..40).map(|_| vault.search_all(query, 20).elapsed_ms).collect();
        own.sort_by(f64::total_cmp);
        println!("    {:.3} ms  {query}", own[20]);
    }
}

fn main() {
    let _ = remove();
    let dir = tempfile::tempdir().expect("a folder");
    let vault = WorkspaceVault::open_or_init(dir.path(), "Bench").expect("a vault");
    let mut words = Words(7);
    for i in 0..NOTES {
        let body: Vec<String> = (0..120).map(|_| words.word()).collect();
        let raw = format!("---\nid: n{i}\ntitle: \"Note {i} {}\"\n---\n\n{} number {i}\n", words.word(), body.join(" "));
        atomic_write(&dir.path().join(format!("Notes/{}/Note {i}.md", i % 40)), raw.as_bytes()).expect("a note");
    }
    let started = Instant::now();
    let stats = vault.sync_index().expect("an index");
    println!("first index of {} notes: {:.1} s", stats.total, started.elapsed().as_secs_f64());
    let started = Instant::now();
    let again = vault.sync_index().expect("an index");
    println!("sync with nothing changed: {:.0} ms, {} changed", started.elapsed().as_secs_f64() * 1000.0, again.changed);
    println!("engine: {}", vault.search_engine());
    measure(&vault, "keyword");

    let Some(from) = std::env::args().nth(1) else { return };
    let files: Vec<(&str, Vec<u8>)> = MODEL.files.iter().map(|f| (f.name, std::fs::read(format!("{from}/{}", f.name)).expect("a model file"))).collect();
    let model = Model::parse(MODEL.name, &files[0].1, &files[1].1).expect("the model");
    let pair = |a: &str, b: &str| similarity(&model.encode(a).expect("a"), &model.encode(b).expect("b"));
    println!("gym and fitness club {:.3}, budget and gym {:.3}", pair("How do I cancel my gym membership?", "Stop paying for the fitness club"), pair("Quarterly budget review with the finance team", "How do I cancel my gym membership?"));
    install(&files).expect("installed");
    let started = Instant::now();
    let stats = vault.sync_index().expect("an index");
    println!("embedded {} notes: {:.1} s", stats.embedded, started.elapsed().as_secs_f64());
    println!("engine: {}", vault.search_engine());
    measure(&vault, "hybrid");
}
