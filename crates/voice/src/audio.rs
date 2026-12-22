//! PCM decoding and resampling to the 16 kHz mono signal the recognizer needs.

use serde::Deserialize;

use crate::error::{Error, Result};

pub const RATE: u32 = 16_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    /// Signed 16-bit little endian.
    S16,
    /// 32-bit float little endian.
    F32,
}

impl Format {
    fn width(self) -> usize {
        match self {
            Self::S16 => 2,
            Self::F32 => 4,
        }
    }
}

/// How raw samples are laid out. Channels are interleaved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub rate: u32,
    pub channels: u16,
    pub format: Format,
}

impl Shape {
    pub fn check(&self) -> Result<()> {
        if !(8_000..=192_000).contains(&self.rate) {
            return Err(Error::Invalid("Use a sample rate from 8,000 to 192,000 Hz.".into()));
        }
        if !(1..=8).contains(&self.channels) {
            return Err(Error::Invalid("Use one to eight channels.".into()));
        }
        Ok(())
    }

    /// Mono samples between -1 and 1.
    pub fn decode(&self, bytes: &[u8]) -> Result<Vec<f32>> {
        self.check()?;
        let channels = usize::from(self.channels);
        if !bytes.len().is_multiple_of(self.format.width() * channels) {
            return Err(Error::Invalid("The audio ends in the middle of a sample.".into()));
        }
        let samples: Vec<f32> = match self.format {
            Format::S16 => bytes.as_chunks().0.iter().map(|b| f32::from(i16::from_le_bytes(*b)) / 32_768.0).collect(),
            Format::F32 => bytes
                .as_chunks()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .map(|x| if x.is_finite() { x.clamp(-1.0, 1.0) } else { 0.0 })
                .collect(),
        };
        if channels == 1 {
            return Ok(samples);
        }
        Ok(samples.chunks_exact(channels).map(|frame| frame.iter().sum::<f32>() / channels as f32).collect())
    }
}

/// The layout and samples of a RIFF WAVE file.
pub fn wav(bytes: &[u8]) -> Result<(Shape, &[u8])> {
    let broken = || Error::Invalid("This WAV file is damaged or not supported. Use 16-bit or float PCM.".into());
    let half = |b: &[u8], at: usize| b.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let word = |b: &[u8], at: usize| b.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
        return Err(broken());
    }
    let (mut at, mut shape) = (12, None);
    while let Some(size) = word(bytes, at + 4) {
        let body = &bytes[at + 8..];
        // A recorder that crashed leaves a data size of zero or one past the end of the file.
        let chunk = &body[..body.len().min(size as usize)];
        match &bytes[at..at + 4] {
            b"fmt " => {
                let tag = match half(chunk, 0).ok_or_else(broken)? {
                    0xFFFE => half(chunk, 24).ok_or_else(broken)?,
                    tag => tag,
                };
                let format = match (tag, half(chunk, 14)) {
                    (1, Some(16)) => Format::S16,
                    (3, Some(32)) => Format::F32,
                    _ => return Err(broken()),
                };
                shape = Some(Shape {
                    rate: word(chunk, 4).ok_or_else(broken)?,
                    channels: half(chunk, 2).ok_or_else(broken)?,
                    format,
                });
            }
            b"data" => {
                let shape = shape.ok_or_else(broken)?;
                shape.check()?;
                let data = if size == 0 { body } else { chunk };
                let frame = shape.format.width() * usize::from(shape.channels);
                return Ok((shape, &data[..data.len() - data.len() % frame]));
            }
            _ => {}
        }
        at += 8 + size as usize + size as usize % 2;
    }
    Err(broken())
}

const CROSSINGS: f64 = 32.0;
const ROLLOFF: f64 = 0.94;
const KAISER: f64 = 7.86;

/// Streaming polyphase resampler to 16 kHz. Holds a few milliseconds of audio, whatever the input length.
pub struct Resampler {
    up: usize,
    down: usize,
    taps: usize,
    /// `up` filters of `taps` coefficients.
    bank: Vec<f32>,
    tail: Vec<f32>,
    phase: usize,
    taken: u64,
    given: u64,
}

impl Resampler {
    pub fn new(rate: u32) -> Self {
        let (mut a, mut b) = (rate as usize, RATE as usize);
        while b > 0 {
            (a, b) = (b, a % b);
        }
        let (up, down) = (RATE as usize / a, rate as usize / a);
        if up == down {
            return Self { up, down, taps: 0, bank: vec![], tail: vec![], phase: 0, taken: 0, given: 0 };
        }
        let cutoff = (up as f64 / down as f64).min(1.0) * ROLLOFF;
        let half = (CROSSINGS / cutoff).ceil() as usize;
        let taps = half * 2;
        let mut bank = Vec::with_capacity(up * taps);
        for phase in 0..up {
            let row: Vec<f64> = (0..taps)
                .map(|k| {
                    let t = k as f64 - half as f64 + 1.0 - phase as f64 / up as f64;
                    let x = std::f64::consts::PI * cutoff * t;
                    let sinc = if x.abs() < 1e-9 { 1.0 } else { x.sin() / x };
                    sinc * bessel(KAISER * (1.0 - (t / half as f64).powi(2)).max(0.0).sqrt())
                })
                .collect();
            let sum: f64 = row.iter().sum();
            bank.extend(row.iter().map(|c| (c / sum) as f32));
        }
        Self { up, down, taps, bank, tail: vec![0.0; half - 1], phase: 0, taken: 0, given: 0 }
    }

    pub fn push(&mut self, input: &[f32]) -> Vec<f32> {
        self.taken += input.len() as u64;
        if self.taps == 0 {
            return input.to_vec();
        }
        self.tail.extend_from_slice(input);
        let mut out = Vec::with_capacity(input.len() * self.up / self.down + 1);
        let mut at = 0;
        while at + self.taps <= self.tail.len() {
            let filter = &self.bank[self.phase * self.taps..][..self.taps];
            out.push(dot(filter, &self.tail[at..at + self.taps]));
            self.phase += self.down;
            at += self.phase / self.up;
            self.phase %= self.up;
        }
        self.tail.drain(..at.min(self.tail.len()));
        self.given += out.len() as u64;
        out
    }

    /// The last samples, which were waiting for audio that will not come.
    pub fn finish(&mut self) -> Vec<f32> {
        if self.taps == 0 {
            return vec![];
        }
        let total = (self.taken * self.up as u64).div_ceil(self.down as u64);
        let (missing, taken) = (total.saturating_sub(self.given) as usize, self.taken);
        let mut out = self.push(&vec![0.0; self.taps]);
        self.taken = taken;
        out.truncate(missing);
        out
    }
}

fn bessel(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0, 1.0);
    for k in 1..40 {
        term *= (x / 2.0 / f64::from(k)).powi(2);
        sum += term;
    }
    sum
}

/// Eight running sums, so the compiler can use vector instructions.
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut lanes = [0f32; 8];
    let ((a, a_rest), (b, b_rest)) = (a.as_chunks::<8>(), b.as_chunks::<8>());
    for (x, y) in a.iter().zip(b) {
        for i in 0..8 {
            lanes[i] += x[i] * y[i];
        }
    }
    lanes.iter().sum::<f32>() + a_rest.iter().zip(b_rest).map(|(x, y)| x * y).sum::<f32>()
}

/// Samples that start at `at` milliseconds, without those before `next`, which arrived earlier.
pub(crate) fn unheard(samples: &[f32], rate: u32, at: f64, next: f64) -> &[f32] {
    let repeated = next - at;
    // Positions are rounded to a millisecond, so a smaller overlap is none.
    let skip = if repeated > 1.0 { (repeated * f64::from(rate) / 1000.0).round() as usize } else { 0 };
    samples.get(skip..).unwrap_or_default()
}

/// A whole clip as 16 kHz mono.
pub fn speech(shape: Shape, bytes: &[u8]) -> Result<Vec<f32>> {
    let samples = shape.decode(bytes)?;
    let mut resampler = Resampler::new(shape.rate);
    let mut out = resampler.push(&samples);
    out.extend(resampler.finish());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, hz: f64, seconds: f64) -> Vec<f32> {
        (0..(f64::from(rate) * seconds) as usize)
            .map(|i| (std::f64::consts::TAU * hz * i as f64 / f64::from(rate)).sin() as f32 * 0.5)
            .collect()
    }

    #[test]
    fn only_samples_that_did_not_arrive_before_are_kept() {
        let samples = tone(48_000, 440.0, 0.5);
        assert_eq!(unheard(&samples, 48_000, 1_000.0, 1_000.5).len(), 24_000);
        assert_eq!(unheard(&samples, 48_000, 1_000.0, 900.0).len(), 24_000);
        assert_eq!(unheard(&samples, 48_000, 1_000.0, 1_250.0), &samples[12_000..]);
        assert!(unheard(&samples, 48_000, 1_000.0, 1_500.0).is_empty());
        assert!(unheard(&samples, 48_000, 1_000.0, 9_000.0).is_empty());
    }

    fn resample(rate: u32, input: &[f32], block: usize) -> Vec<f32> {
        let mut resampler = Resampler::new(rate);
        let mut out: Vec<f32> = input.chunks(block).flat_map(|part| resampler.push(part)).collect();
        out.extend(resampler.finish());
        out
    }

    fn rms(samples: &[f32]) -> f64 {
        (samples.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / samples.len() as f64).sqrt()
    }

    #[test]
    fn a_tone_keeps_its_pitch_phase_and_level_from_every_common_rate() {
        for rate in [8_000, 11_025, 22_050, 24_000, 32_000, 44_100, 48_000, 96_000, 44_099] {
            let out = resample(rate, &tone(rate, 1_000.0, 1.0), 441);
            let ideal = tone(RATE, 1_000.0, 1.0);
            assert!(out.len().abs_diff(ideal.len()) <= 1, "{rate}: {} samples", out.len());
            // The filter needs a full window on both sides, so the edges are not compared.
            let error: Vec<f32> = (400..15_600).map(|i| out[i] - ideal[i]).collect();
            let ratio = 20.0 * (rms(&error) / rms(&ideal)).log10();
            assert!(ratio < -65.0, "{rate} Hz: error at {ratio:.1} dB");
        }
    }

    #[test]
    fn sound_above_eight_kilohertz_is_removed_instead_of_folded_back() {
        for (rate, hz) in [(48_000, 9_000.0), (48_000, 15_000.0), (44_100, 12_000.0), (96_000, 30_000.0)] {
            let out = resample(rate, &tone(rate, hz, 0.5), 480);
            let left = 20.0 * (rms(&out[400..7_600]) / 0.3536).log10();
            assert!(left < -65.0, "{hz} Hz at {rate}: {left:.1} dB left");
        }
    }

    #[test]
    fn block_size_does_not_change_the_result() {
        let input = tone(44_100, 440.0, 0.3);
        let whole = resample(44_100, &input, input.len());
        assert_eq!(whole, resample(44_100, &input, 128));
        assert_eq!(whole, resample(44_100, &input, 1));
    }

    #[test]
    fn sixteen_bit_and_float_stereo_decode_to_the_same_mono() {
        let pairs = [(0.5f32, 0.25f32), (-0.5, 0.0), (1.0, 1.0)];
        let floats: Vec<u8> = pairs.iter().flat_map(|p| [p.0, p.1]).flat_map(f32::to_le_bytes).collect();
        let ints: Vec<u8> =
            pairs.iter().flat_map(|p| [p.0, p.1]).flat_map(|x| ((x * 32_767.0) as i16).to_le_bytes()).collect();
        let shape = |format| Shape { rate: 48_000, channels: 2, format };
        let (a, b) = (shape(Format::F32).decode(&floats).unwrap(), shape(Format::S16).decode(&ints).unwrap());
        assert_eq!(a, [0.375, -0.25, 1.0]);
        assert!(a.iter().zip(&b).all(|(a, b)| (a - b).abs() < 1e-4));
        assert!(shape(Format::S16).decode(&ints[1..]).is_err());
        assert_eq!(shape(Format::F32).decode(&[f32::NAN, 7.0].map(f32::to_le_bytes).concat()).unwrap(), [0.5]);
    }

    #[test]
    fn wav_headers_are_read_and_damaged_ones_refused() {
        let file = include_bytes!("../tests/data/jfk.wav");
        let (shape, data) = wav(file).unwrap();
        assert_eq!(shape, Shape { rate: 16_000, channels: 1, format: Format::S16 });
        assert_eq!(data.len(), 352_000);
        assert!(wav(&file[..30]).is_err());
        assert!(wav(b"not audio").is_err());
        let mut wide = file.to_vec();
        wide[34] = 24;
        assert!(wav(&wide).is_err());
    }
}
