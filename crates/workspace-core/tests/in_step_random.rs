//! Thousands of random edits, renames and deletions on two Macs and a server, with cut connections,
//! crashes between any two steps and clocks that are wrong. At the end all three are equal and no
//! text is lost.
//!
//! For a long run: `MERCURY_SYNC_ROUNDS=2000000 cargo test --release -p workspace-core --test all
//! in_step_random::`. A failure names its seed; `MERCURY_SYNC_SEED=<seed> MERCURY_SYNC_ROUNDS=1`
//! runs that one again.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

use workspace_core::format::version_of;
use workspace_core::sync::{Asked, Base, Cut, Deletions, Done, Entry, Had, Listing, Memory, Report, Side, key, run};

struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// Fails the call it is set to: before the call did anything, or after.
#[derive(Default)]
struct Fuse {
    left: Cell<Option<usize>>,
    after: Cell<bool>,
}

impl Fuse {
    fn call<T>(&self, effect: impl FnOnce() -> T) -> Result<T, Cut> {
        match self.left.get() {
            Some(0) => {
                self.left.set(Some(usize::MAX));
                if self.after.get() {
                    effect();
                }
                Err(Cut("cut".into()))
            }
            Some(left) if left == usize::MAX => Err(Cut("still cut".into())),
            left => {
                self.left.set(left.map(|left| left - 1));
                Ok(effect())
            }
        }
    }
}

/// A folder in memory, with names that are one file whatever their capitals and accents.
#[derive(Default)]
struct Disk {
    /// Path, text and when it was written: a file that is renamed keeps that, one that is made
    /// again does not.
    files: BTreeMap<String, (String, String, usize)>,
    trash: Vec<String>,
    writes: usize,
}

impl Disk {
    fn append(&mut self, at: &str, path: &str, text: &str) {
        self.writes += 1;
        let file = self.files.entry(at.to_string()).or_insert_with(|| (path.to_string(), String::new(), 0));
        file.1.push_str(text);
        file.2 = self.writes;
    }
}

struct Link<'a>(&'a mut Disk, &'a Fuse);

impl Side for Link<'_> {
    fn list(&mut self, _: &str) -> Result<Listing, Cut> {
        let files = &self.0.files;
        self.1.call(|| Listing {
            there: true,
            files: files
                .iter()
                .map(|(at, (path, text, written))| {
                    let version = version_of(text.as_bytes());
                    (at.clone(), Entry { path: path.clone(), version, stamp: written.to_string(), locked: false, note: None, of: None })
                })
                .collect(),
            unknown: BTreeMap::new(),
        })
    }

    fn read(&mut self, path: &str) -> Result<Option<Vec<u8>>, Cut> {
        let found = self.0.files.get(&key(path)).map(|(_, text, _)| text.clone().into_bytes());
        self.1.call(|| found)
    }

    fn write(&mut self, path: &str, content: &[u8], expected: Option<&str>) -> Result<Done, Cut> {
        let disk = &mut *self.0;
        self.1.call(|| {
            let found = disk.files.get(&key(path)).map(|(_, text, _)| version_of(text.as_bytes()));
            if found.as_deref() != expected {
                return Done::Changed;
            }
            let text = String::from_utf8(content.to_vec()).unwrap();
            disk.writes += 1;
            let file = disk.files.entry(key(path)).or_insert_with(|| (path.to_string(), String::new(), 0));
            (file.1, file.2) = (text, disk.writes);
            Done::Done(disk.writes.to_string())
        })
    }

    fn trash(&mut self, path: &str, expected: &str) -> Result<Done, Cut> {
        let disk = &mut *self.0;
        self.1.call(|| {
            if disk.files.get(&key(path)).map(|(_, text, _)| version_of(text.as_bytes())).as_deref() != Some(expected) {
                return Done::Changed;
            }
            let (_, text, _) = disk.files.remove(&key(path)).unwrap();
            disk.trash.push(text);
            Done::Done(String::new())
        })
    }

    fn rename(&mut self, from: &str, to: &str, expected: &str) -> Result<Done, Cut> {
        let disk = &mut *self.0;
        self.1.call(|| match disk.files.get_mut(&key(from)) {
            Some(file) if version_of(file.1.as_bytes()) == expected => {
                file.0 = to.to_string();
                Done::Done(file.2.to_string())
            }
            _ => Done::Changed,
        })
    }

    fn moved(&mut self, path: &str, expected: &str, to: &str) -> Result<Done, Cut> {
        let disk = &mut *self.0;
        self.1.call(|| {
            let version = |at: &str| disk.files.get(&key(at)).map(|(_, text, _)| version_of(text.as_bytes()));
            if version(path).as_deref() != Some(expected) || version(to).is_none() {
                return Done::Changed;
            }
            // No trash, but only while the same words are under the new name.
            let same = version(to).as_deref() == Some(expected);
            let (_, text, _) = disk.files.remove(&key(path)).unwrap();
            if !same {
                disk.trash.push(text);
            }
            Done::Done(String::new())
        })
    }

    fn make(&mut self, _: &str) -> Result<(), Cut> {
        self.1.call(|| ())
    }
}

/// What a Mac remembers. A crash loses what was not yet stored.
struct Kept<'a> {
    stored: &'a mut Base,
    held: Base,
    keep: &'a mut BTreeSet<String>,
    unsaved: usize,
    fuse: &'a Fuse,
}

impl Memory for Kept<'_> {
    fn base(&mut self) -> Result<Base, Cut> {
        self.fuse.call(|| self.held.clone())
    }

    fn record(&mut self, at: &str, had: Option<Had>) -> Result<(), Cut> {
        let (held, stored, unsaved) = (&mut self.held, &mut *self.stored, &mut self.unsaved);
        self.fuse.call(|| {
            match had {
                Some(had) => held.insert(at.into(), had),
                None => held.remove(at),
            };
            *unsaved += 1;
            if *unsaved >= 3 {
                *stored = held.clone();
                *unsaved = 0;
            }
        })
    }

    fn save(&mut self) -> Result<(), Cut> {
        let (held, stored, unsaved) = (&self.held, &mut *self.stored, &mut self.unsaved);
        self.fuse.call(|| {
            *stored = held.clone();
            *unsaved = 0;
        })
    }

    fn keep(&mut self, at: &str) -> Result<(), Cut> {
        let keep = &mut *self.keep;
        self.fuse.call(|| {
            keep.insert(at.into());
        })
    }
}

#[derive(Default)]
struct Mac {
    disk: Disk,
    base: Base,
    keep: BTreeSet<String>,
    yes: Deletions,
}

#[derive(Default)]
struct World {
    server: Disk,
    macs: [Mac; 2],
    tokens: usize,
    /// Tokens in a file that somebody deleted.
    let_go: BTreeSet<String>,
}

const NAMES: [&str; 8] = ["Plan.md", "plan.md", "Caf\u{e9}.md", "Cafe\u{301}.md", "Sub/Log.md", "sub/log 2.md", "Boat.md", "Sail.md"];
const DATES: [&str; 3] = ["2026-12-24", "1999-01-01", "2100-01-01"];

impl World {
    fn disk(&mut self, at: usize) -> &mut Disk {
        match at {
            2 => &mut self.server,
            mac => &mut self.macs[mac].disk,
        }
    }

    fn token(&mut self) -> String {
        self.tokens += 1;
        format!("tok-{}\n", self.tokens)
    }

    fn create(&mut self, at: usize, name: String) {
        let token = self.token();
        let disk = self.disk(at);
        let path = format!("F/{name}");
        disk.append(&key(&path), &path, &token);
    }

    fn any(&mut self, at: usize, random: &mut Random) -> Option<String> {
        let files = &self.disk(at).files;
        let at = random.below(files.len().max(1));
        files.keys().nth(at).cloned()
    }

    fn delete(&mut self, at: usize, one: &str) {
        if let Some((_, text, _)) = self.disk(at).files.remove(one) {
            self.let_go.extend(text.lines().map(str::to_string));
            self.disk(at).trash.push(text);
        }
    }

    /// Something a person does on a Mac or in the server's window.
    fn act(&mut self, random: &mut Random) {
        let at = random.below(3);
        match random.below(20) {
            0..=7 => self.create(at, NAMES[random.below(NAMES.len())].into()),
            8..=11 => {
                if let Some(one) = self.any(at, random) {
                    let token = self.token();
                    self.disk(at).append(&one, "", &token);
                }
            }
            12..=14 => {
                if let Some(one) = self.any(at, random) {
                    self.delete(at, &one);
                }
            }
            15..=16 => {
                let to = format!("F/{}", NAMES[random.below(NAMES.len())]);
                if let Some(one) = self.any(at, random) {
                    let disk = self.disk(at);
                    if !disk.files.contains_key(&key(&to)) {
                        let (_, text, written) = disk.files.remove(&one).unwrap();
                        disk.files.insert(key(&to), (to, text, written));
                    }
                }
            }
            // Many files at once, and most of them away again: the large deletion that waits.
            // A name whose capitals or accents change, and nothing else.
            17 => {
                if let Some(one) = self.any(at, random) {
                    let to = NAMES.iter().map(|name| format!("F/{name}")).find(|to| key(to) == one && self.disk(at).files[&one].0 != *to);
                    if let Some(to) = to {
                        self.disk(at).files.get_mut(&one).unwrap().0 = to;
                    }
                }
            }
            18 if random.below(12) == 0 => {
                let first = self.tokens;
                for n in 0..30 {
                    self.create(at, format!("bulk {first} {n}.md"));
                }
            }
            19 if random.below(6) == 0 => {
                let many: Vec<String> = self.disk(at).files.keys().filter(|at| at.contains("bulk")).take(25).cloned().collect();
                for one in many {
                    self.delete(at, &one);
                }
            }
            _ => {}
        }
    }

    fn sync(&mut self, mac: usize, random: &mut Random, fuse: &Fuse) -> Result<Report, Cut> {
        let date = DATES[random.below(DATES.len())];
        let Mac { disk, base, keep, yes } = &mut self.macs[mac];
        let (near, server) = (disk, &mut self.server);
        let kept_keys = keep.clone();
        let mut memory = Kept { held: base.clone(), stored: base, keep, unsaved: 0, fuse };
        let asked = Asked { folder: "F", kept: &kept_keys, yes, date, from: "Mac" };
        // To read what happened after a failure: MERCURY_SYNC_TRACE=1 with the seed and --nocapture.
        let trace = std::env::var_os("MERCURY_SYNC_TRACE").is_some();
        if trace {
            let base: Vec<_> = memory.held.values().map(|h| (&h.path, &h.version, &h.here, &h.there)).collect();
            eprintln!("SYNC mac{mac} keep={:?} cut after {:?}\n  near={:?}\n  server={:?}\n  base={base:?}", memory.keep, fuse.left.get(), near.files.values(), server.files.values());
        }
        let report = run(&mut Link(near, fuse), &mut Link(server, fuse), &mut memory, &asked, &mut |plan| {
            if trace {
                plan.changes.iter().for_each(|c| eprintln!("   {:?} {}", c.step, c.key));
            }
            Ok(())
        });
        if trace {
            eprintln!("   -> {report:?}");
        }
        // A connection that was cut leaves the program running, which stores what it knows. A crash
        // does not.
        if report.is_ok() || random.below(2) == 0 {
            *memory.stored = memory.held.clone();
        }
        report
    }

    /// Everything heals, and the person says yes to what waits.
    fn settle(&mut self, random: &mut Random) {
        for _ in 0..12 {
            let mut quiet = true;
            for mac in 0..2 {
                let report = self.sync(mac, random, &Fuse::default()).unwrap();
                quiet &= report.in_step() && report.sent + report.taken + report.trashed_here + report.trashed_there == 0;
                assert!(report.stopped.is_none() && report.skipped.is_empty(), "{report:?}");
                self.macs[mac].yes = report.waiting;
            }
            if quiet {
                return;
            }
        }
        panic!("the Macs never came to rest");
    }

    fn check(&self) {
        let texts = |disk: &Disk| disk.files.iter().map(|(at, (_, text, _))| (at.clone(), text.clone())).collect::<BTreeMap<_, _>>();
        for mac in &self.macs {
            assert_eq!(texts(&mac.disk), texts(&self.server), "the sides differ");
        }
        let live: BTreeSet<&str> = self.server.files.values().flat_map(|(_, text, _)| text.lines()).collect();
        let trashed: BTreeSet<&str> = [&self.server, &self.macs[0].disk, &self.macs[1].disk].iter().flat_map(|d| d.trash.iter().flat_map(|t| t.lines())).collect();
        for n in 1..=self.tokens {
            let token = format!("tok-{n}");
            if !live.contains(token.as_str()) {
                assert!(self.let_go.contains(&token), "{token} is gone although nobody deleted it");
                assert!(trashed.contains(token.as_str()), "{token} is not even in a trash");
            }
        }
    }
}

struct Named(u64);

impl Drop for Named {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("failed with MERCURY_SYNC_SEED={}", self.0);
        }
    }
}

fn number(name: &str) -> Option<u64> {
    std::env::var(name).ok().and_then(|value| value.parse().ok())
}

#[test]
fn any_order_of_edits_cuts_and_crashes_ends_equal_with_no_text_lost() {
    let rounds = number("MERCURY_SYNC_ROUNDS").unwrap_or(600);
    let first = number("MERCURY_SYNC_SEED").unwrap_or(1);
    for seed in first..first + rounds {
        let _named = Named(seed);
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut world = World::default();
        for _ in 0..80 {
            if random.below(3) == 0 {
                let fuse = Fuse::default();
                if random.below(2) == 0 {
                    fuse.left.set(Some(random.below(25)));
                    fuse.after.set(random.below(2) == 0);
                }
                let mac = random.below(2);
                if let Ok(report) = world.sync(mac, &mut random, &fuse) {
                    // Somebody looks at what waits now and then, and says yes, or keeps the files.
                    let waiting = report.waiting;
                    match random.below(3) {
                        0 => world.macs[mac].yes = waiting,
                        1 => world.macs[mac].base.retain(|_, had| !waiting.here.contains(&had.path) && !waiting.there.contains(&had.path)),
                        _ => world.macs[mac].yes = Deletions::default(),
                    }
                }
            } else {
                world.act(&mut random);
            }
        }
        world.settle(&mut random);
        world.check();
    }
}
