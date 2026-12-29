//! The lock on a backup file: a recovery key made once, and a sealed stream of parts, so that a
//! file that was cut off or changed is refused.
//!
//! `MRCKEEP1 | salt (16) | check (16) | parts`, each part a length and its AES-256-GCM
//! ciphertext. The number of a part and whether it is the last one are in its nonce.

use std::io::{self, Read, Write};

use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::hkdf;
use ring::rand::{SecureRandom, SystemRandom};

use crate::error::{Error, Result, require, valid};

const MAGIC: &[u8; 8] = b"MRCKEEP1";
const PART: usize = 1 << 20;
const TAG: usize = 16;
/// Without I, L, O and U, which are read as something else.
const LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const KEY_LETTERS: usize = 32;

pub const DAMAGED: &str = "This backup is damaged or was changed, so nothing was taken from it.";
pub const WRONG_KEY: &str = "That recovery key does not open this backup.";

/// The recovery key as a person writes it down: eight groups of four.
pub fn new_key() -> Result<String> {
    let bytes: [u8; KEY_LETTERS] = random()?;
    let letters: Vec<char> = bytes.iter().map(|b| LETTERS[usize::from(b % 32)] as char).collect();
    Ok(letters.chunks(4).map(|group| group.iter().collect::<String>()).collect::<Vec<_>>().join("-"))
}

/// The key as it is used to seal single values inside a backup.
pub fn normalized(key: &str) -> Result<String> {
    typed(key)
}

/// The key however it was typed in: any case, with or without the dashes.
fn typed(key: &str) -> Result<String> {
    let mut plain = String::new();
    for letter in key.chars().filter(|c| !c.is_whitespace() && *c != '-') {
        let letter = match letter.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            other => other,
        };
        valid(letter.is_ascii() && LETTERS.contains(&(letter as u8)), WRONG_KEY)?;
        plain.push(letter);
    }
    valid(plain.len() == KEY_LETTERS, "A recovery key has 32 letters and numbers. Check that all of it is there.")?;
    Ok(plain)
}

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0u8; N];
    SystemRandom::new().fill(&mut bytes).map_err(|_| Error::new(500, "No random numbers for a key."))?;
    Ok(bytes)
}

struct Length(usize);

impl hkdf::KeyType for Length {
    fn len(&self) -> usize {
        self.0
    }
}

/// The key of one file, and what tells a wrong recovery key from a damaged file.
fn derive(key: &str, salt: &[u8]) -> Result<(LessSafeKey, [u8; TAG])> {
    let broken = || Error::new(500, "The backup key could not be made.");
    let extracted = hkdf::Salt::new(hkdf::HKDF_SHA256, salt).extract(typed(key)?.as_bytes());
    let mut out = [0u8; 48];
    extracted
        .expand(&[b"mercury backup v1"], Length(out.len()))
        .and_then(|made| made.fill(&mut out))
        .map_err(|_| broken())?;
    let sealing = UnboundKey::new(&AES_256_GCM, &out[..32]).map_err(|_| broken())?;
    let mut check = [0u8; TAG];
    check.copy_from_slice(&out[32..]);
    Ok((LessSafeKey::new(sealing), check))
}

fn nonce(number: u64, last: bool) -> Nonce {
    let mut bytes = [0u8; 12];
    bytes[..8].copy_from_slice(&number.to_le_bytes());
    bytes[11] = u8::from(last);
    Nonce::assume_unique_for_key(bytes)
}

/// Up to `PART` bytes; fewer only at the end.
fn fill(from: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut part = Vec::with_capacity(PART + TAG);
    from.take(PART as u64).read_to_end(&mut part)?;
    Ok(part)
}

fn disk(error: io::Error) -> Error {
    Error::new(500, format!("The backup could not be written or read: {error}"))
}

pub fn seal(key: &str, from: &mut impl Read, to: &mut impl Write) -> Result<()> {
    let salt: [u8; 16] = random()?;
    let (sealing, check) = derive(key, &salt)?;
    let header = [&MAGIC[..], &salt, &check].concat();
    to.write_all(&header).map_err(disk)?;
    let mut part = fill(from).map_err(disk)?;
    for number in 0_u64.. {
        let next = fill(from).map_err(disk)?;
        let last = next.is_empty();
        sealing
            .seal_in_place_append_tag(nonce(number, last), Aad::from(&header), &mut part)
            .map_err(|_| Error::new(500, "The backup could not be sealed."))?;
        to.write_all(&(part.len() as u32).to_le_bytes()).and_then(|()| to.write_all(&part)).map_err(disk)?;
        if last {
            break;
        }
        part = next;
    }
    Ok(())
}

/// Whether a file starts as a sealed backup does.
pub fn is_sealed(start: &[u8]) -> bool {
    start.starts_with(MAGIC)
}

pub fn open(key: &str, from: &mut impl Read, to: &mut impl Write) -> Result<()> {
    let damaged = || Error::new(422, DAMAGED);
    let mut header = [0u8; 40];
    from.read_exact(&mut header).map_err(|_| damaged())?;
    require(is_sealed(&header), 422, DAMAGED)?;
    let (opening, check) = derive(key, &header[8..24])?;
    require(header[24..] == check, 422, WRONG_KEY)?;
    let length = |from: &mut dyn Read| -> Result<Option<usize>> {
        let mut four = Vec::new();
        from.take(4).read_to_end(&mut four).map_err(disk)?;
        if four.is_empty() {
            return Ok(None);
        }
        let four: [u8; 4] = four.try_into().map_err(|_| damaged())?;
        let size = u32::from_le_bytes(four) as usize;
        require((TAG..=PART + TAG).contains(&size), 422, DAMAGED)?;
        Ok(Some(size))
    };
    let mut size = length(from)?.ok_or_else(damaged)?;
    for number in 0_u64.. {
        let mut part = vec![0u8; size];
        from.read_exact(&mut part).map_err(|_| damaged())?;
        let next = length(from)?;
        let plain = opening
            .open_in_place(nonce(number, next.is_none()), Aad::from(&header), &mut part)
            .map_err(|_| damaged())?;
        to.write_all(plain).map_err(disk)?;
        match next {
            Some(next) => size = next,
            None => break,
        }
    }
    Ok(())
}
