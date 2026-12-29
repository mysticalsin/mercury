//! Three hours of two-sided audio must not grow this process. Alone in its file, so nothing else counts.

mod common;

use std::sync::Arc;
use std::time::Instant;

use common::{Echo, eventually, tone};
use voice::meeting::Status;
use voice::{Format, Meetings, Options, Shape, Speaker};

/// Megabytes this process holds in memory.
fn memory() -> f64 {
    let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output();
    String::from_utf8(out.unwrap().stdout).unwrap().trim().parse::<f64>().unwrap() / 1024.0
}

#[test]
fn three_hours_of_meeting_stay_in_constant_memory() {
    let dir = tempfile::tempdir().unwrap();
    let meetings = Meetings::new(dir.path(), Arc::new(Echo), Arc::new(|_| {}));
    let id = meetings.start(Options { keep_audio: false, ..Options::default() }).unwrap().id;
    // What a microphone and a system tap deliver: 48 kHz mono and 16 kHz float stereo, taking turns.
    let you = Shape { rate: 48_000, channels: 1, format: Format::S16 };
    let others = Shape { rate: 16_000, channels: 2, format: Format::F32 };
    let speech = [tone(48_000, 5.0, 0.3), tone(48_000, 5.0, 0.0)].concat();
    let reply: Vec<u8> = [tone(16_000, 5.0, 0.0), tone(16_000, 5.0, 0.3)]
        .concat()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| f32::from(i16::from_le_bytes(*b)) / 32_768.0)
        .flat_map(|x| [x, x])
        .flat_map(f32::to_le_bytes)
        .collect();
    let started = Instant::now();
    let mut samples = vec![];
    for ten_seconds in 0..3 * 3600 / 10 {
        for (you_say, they_say) in speech.chunks(48_000).zip(reply.chunks(64_000)) {
            meetings.append(&id, Speaker::You, you, you_say, None).unwrap();
            meetings.append(&id, Speaker::Others, others, they_say, None).unwrap();
        }
        if ten_seconds % 60 == 59 {
            samples.push(memory());
        }
    }
    let fed = started.elapsed();
    meetings.stop(&id).unwrap();
    eventually("the transcript", || meetings.get(&id).unwrap().0.status == Status::Done);
    samples.push(memory());
    let (state, lines) = meetings.get(&id).unwrap();
    println!("fed in {fed:?}, transcribed in {:?}, {} lines, megabytes: {samples:.0?}", started.elapsed(), lines.len());
    assert_eq!(state.recorded, 3 * 3_600_000);
    assert!(lines.len() > 800, "{} lines", lines.len());
    // The audio itself is 690 MB at 16 kHz.
    let after_ten_minutes = samples[0];
    let most = samples.iter().copied().fold(0.0, f64::max);
    assert!(most < after_ten_minutes + 24.0, "memory grew from {after_ten_minutes:.0} to {most:.0} MB");
}
