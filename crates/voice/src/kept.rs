//! The sound of a meeting that the person chose to keep: both sides mixed, a quarter of the size,
//! and sealed block by block under a key of its own, so that playing opens only what is asked for.
//! It stays on this computer until its day, and a locked meeting takes the key with it.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};

use crate::{Error, Result};

const RATE: usize = 16_000;
/// Seconds in one block.
pub const BLOCK_SECONDS: u64 = 10;
const SAMPLES: usize = RATE * BLOCK_SECONDS as usize;
/// Where the decoder starts from, then two samples a byte.
const PLAIN: usize = 4 + SAMPLES / 2;
const SEALED: usize = PLAIN + 16;
/// The field its key is sealed under.
const FIELD: &str = "meeting_sound";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sound {
    /// The sealed key. Empty while the meeting is locked.
    key: String,
    /// When it is deleted, in milliseconds.
    pub until: u64,
    pub seconds: u64,
}

fn failed(error: impl std::fmt::Display) -> Error {
    Error::io("The sound of this meeting could not be kept or read", std::io::Error::other(error.to_string()))
}

fn files(dir: &Path, meeting: &str) -> Result<(PathBuf, PathBuf)> {
    let plain = !meeting.is_empty() && meeting.len() <= 80 && meeting.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if !plain {
        return Err(Error::Missing("This meeting has no kept sound.".into()));
    }
    Ok((dir.join(format!("{meeting}.json")), dir.join(format!("{meeting}.sound"))))
}

fn account(meeting: &str) -> String {
    let hex: String = meeting.bytes().map(|b| format!("{b:02x}")).collect();
    format!("{FIELD}_{hex}")
}

const STEPS: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107, 118, 130, 143,
    157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552,
    1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493, 10442, 11487,
    12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];

/// IMA ADPCM: each sample as the step from the one before, in four bits.
#[derive(Clone, Copy, Default)]
struct Adpcm {
    value: i32,
    index: i32,
}

impl Adpcm {
    fn step(&mut self, code: u8) -> i16 {
        let step = STEPS[self.index as usize];
        let mut change = step >> 3;
        for (bit, part) in [(4, step), (2, step >> 1), (1, step >> 2)] {
            if code & bit != 0 {
                change += part;
            }
        }
        self.value = (self.value + if code & 8 != 0 { -change } else { change }).clamp(-32768, 32767);
        self.index = (self.index + [-1, -1, -1, -1, 2, 4, 6, 8][(code & 7) as usize]).clamp(0, 88);
        self.value as i16
    }

    fn encode(&mut self, sample: i16) -> u8 {
        let step = STEPS[self.index as usize];
        let difference = i32::from(sample) - self.value;
        let mut code = if difference < 0 { 8 } else { 0 };
        let mut left = difference.abs();
        for (bit, part) in [(4, step), (2, step >> 1), (1, step >> 2)] {
            if left >= part {
                code |= bit;
                left -= part;
            }
        }
        self.step(code);
        code
    }
}

fn cipher(key: &[u8]) -> Result<LessSafeKey> {
    Ok(LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).map_err(failed)?))
}

fn nonce(block: u64) -> Nonce {
    let mut bytes = [0u8; 12];
    bytes[..8].copy_from_slice(&block.to_le_bytes());
    Nonce::assume_unique_for_key(bytes)
}

/// Up to one block of samples of one side, and nothing more when that side has ended.
fn side(file: &mut Option<File>) -> Result<Vec<i16>> {
    let mut bytes = Vec::new();
    if let Some(file) = file {
        file.take((SAMPLES * 2) as u64).read_to_end(&mut bytes).map_err(failed)?;
    }
    Ok(bytes.chunks_exact(2).map(|pair| i16::from_le_bytes([pair[0], pair[1]])).collect())
}

/// The key is in this file, so it is replaced whole: half of it would lose the sound.
fn save(path: &Path, sound: &Sound) -> Result<()> {
    let next = path.with_extension("next");
    fs::write(&next, serde_json::to_vec(sound).map_err(failed)?).map_err(failed)?;
    fs::rename(&next, path).map_err(failed)
}

/// Keeps the sound of the recording in `recording` as the sound of `meeting` until `until`. When
/// it fails, nothing of it is left behind.
pub fn keep(dir: &Path, vault: &Path, meeting: &str, recording: &Path, until: u64) -> Result<()> {
    seal(dir, vault, meeting, recording, until).inspect_err(|_| remove(dir, meeting))
}

fn seal(dir: &Path, vault: &Path, meeting: &str, recording: &Path, until: u64) -> Result<()> {
    let (about, data) = files(dir, meeting)?;
    let mut sides = [File::open(recording.join("you.pcm")).ok(), File::open(recording.join("others.pcm")).ok()];
    if sides.iter().all(Option::is_none) {
        return Ok(());
    }
    fs::create_dir_all(dir).map_err(failed)?;
    let mut key = [0u8; 32];
    SystemRandom::new().fill(&mut key).map_err(failed)?;
    let cipher = cipher(&key)?;
    let mut out = File::create(&data).map_err(failed)?;
    let (mut state, mut samples) = (Adpcm::default(), 0u64);
    for block in 0.. {
        let [mine, theirs] = [side(&mut sides[0])?, side(&mut sides[1])?];
        let length = mine.len().max(theirs.len());
        if length == 0 {
            break;
        }
        let at = |side: &[i16], at: usize| i32::from(side.get(at).copied().unwrap_or(0));
        let mut plain = vec![0u8; PLAIN];
        plain[..2].copy_from_slice(&(state.value as i16).to_le_bytes());
        plain[2] = state.index as u8;
        for n in 0..SAMPLES {
            let mixed = (at(&mine, n) + at(&theirs, n)).clamp(-32768, 32767) as i16;
            plain[4 + n / 2] |= state.encode(mixed) << (n % 2 * 4);
        }
        cipher.seal_in_place_append_tag(nonce(block), Aad::from(meeting.as_bytes()), &mut plain).map_err(failed)?;
        out.write_all(&plain).map_err(failed)?;
        samples += length as u64;
    }
    let hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
    let key = guard::secrets::seal_secret(vault, &account(meeting), &hex).map_err(failed)?;
    save(&about, &Sound { key, until, seconds: samples.div_ceil(RATE as u64) })
}

/// What is kept for this meeting. Sound past its day is deleted on the way.
pub fn about(dir: &Path, meeting: &str, now: u64) -> Option<Sound> {
    let (about, _) = files(dir, meeting).ok()?;
    let sound: Sound = serde_json::from_slice(&fs::read(about).ok()?).ok()?;
    if sound.until <= now {
        remove(dir, meeting);
        return None;
    }
    Some(sound)
}

pub fn remove(dir: &Path, meeting: &str) {
    let Ok((about, data)) = files(dir, meeting) else { return };
    if let Ok(Ok(sound)) = fs::read(&about).map(|bytes| serde_json::from_slice::<Sound>(&bytes)) {
        guard::secrets::delete_sealed(FIELD, &sound.key);
    }
    let _ = fs::remove_file(data);
    let _ = fs::remove_file(about);
}

/// Deletes all sound whose day has come.
pub fn expire(dir: &Path, now: u64) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for path in entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")) {
        if let Some(meeting) = path.file_stem().and_then(|name| name.to_str()) {
            about(dir, meeting, now);
        }
    }
}

/// Takes the key away for a lock, which keeps it sealed under the person's passphrase.
pub fn take_key(dir: &Path, vault: &Path, meeting: &str) -> Result<Option<String>> {
    let (about, _) = files(dir, meeting)?;
    let Ok(bytes) = fs::read(&about) else { return Ok(None) };
    let mut sound: Sound = serde_json::from_slice(&bytes).map_err(failed)?;
    if sound.key.is_empty() {
        return Ok(None);
    }
    let key = guard::secrets::open_secret(vault, FIELD, &sound.key).map_err(failed)?;
    guard::secrets::delete_sealed(FIELD, &sound.key);
    sound.key = String::new();
    save(&about, &sound)?;
    Ok(Some(key))
}

pub fn give_key(dir: &Path, vault: &Path, meeting: &str, key: &str) -> Result<()> {
    let (about, _) = files(dir, meeting)?;
    let Ok(bytes) = fs::read(&about) else { return Ok(()) };
    let mut sound: Sound = serde_json::from_slice(&bytes).map_err(failed)?;
    sound.key = guard::secrets::seal_secret(vault, &account(meeting), key).map_err(failed)?;
    save(&about, &sound)
}

/// A sound file of `seconds` from `from`. Only the blocks that hold them are read and opened.
pub fn play(dir: &Path, vault: &Path, meeting: &str, from: u64, seconds: u64, now: u64) -> Result<Vec<u8>> {
    let none = || Error::Missing("This meeting has no kept sound.".into());
    let sound = self::about(dir, meeting, now).filter(|sound| !sound.key.is_empty()).ok_or_else(none)?;
    let hex = guard::secrets::open_secret(vault, FIELD, &sound.key).map_err(failed)?;
    let key: Vec<u8> = (0..hex.len() / 2).filter_map(|at| u8::from_str_radix(hex.get(at * 2..at * 2 + 2)?, 16).ok()).collect();
    let cipher = cipher(&key)?;
    let to = from.saturating_add(seconds).min(sound.seconds);
    if from >= to {
        return Err(Error::Missing("The recording ends before this.".into()));
    }
    let (_, data) = files(dir, meeting)?;
    let mut file = File::open(data).map_err(failed)?;
    let mut pcm = Vec::new();
    for block in from / BLOCK_SECONDS..to.div_ceil(BLOCK_SECONDS) {
        let mut sealed = vec![0u8; SEALED];
        file.seek(SeekFrom::Start(block * SEALED as u64)).map_err(failed)?;
        file.read_exact(&mut sealed).map_err(failed)?;
        let plain = cipher.open_in_place(nonce(block), Aad::from(meeting.as_bytes()), &mut sealed).map_err(failed)?;
        let mut state = Adpcm { value: i32::from(i16::from_le_bytes([plain[0], plain[1]])), index: i32::from(plain[2].min(88)) };
        let start = block * BLOCK_SECONDS;
        for n in 0..SAMPLES {
            let sample = state.step(plain[4 + n / 2] >> (n % 2 * 4) & 15);
            let second = start + (n / RATE) as u64;
            if (from..to).contains(&second) {
                pcm.extend(sample.to_le_bytes());
            }
        }
    }
    Ok(wav(pcm))
}

fn wav(pcm: Vec<u8>) -> Vec<u8> {
    let mut out = Vec::with_capacity(44 + pcm.len());
    out.extend(b"RIFF");
    out.extend((36 + pcm.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    for field in [16u32, 1 | 1 << 16, RATE as u32, RATE as u32 * 2, 2 | 16 << 16] {
        out.extend(field.to_le_bytes());
    }
    out.extend(b"data");
    out.extend((pcm.len() as u32).to_le_bytes());
    out.extend(pcm);
    out
}
