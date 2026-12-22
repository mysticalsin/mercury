//! Finds speech in a 16 kHz signal and cuts it into pieces the recognizer can hear in one pass.

use crate::audio::RATE;

/// 20 milliseconds.
pub const FRAME: usize = RATE as usize / 50;
/// Audio kept before the first voiced frame, so soft consonants are not lost.
const LEAD: usize = 15;
/// Voiced frames in a row that count as speech. A click is shorter.
pub const ONSET: usize = 3;

pub fn level(samples: &[f32]) -> f32 {
    let power = samples.iter().map(|x| x * x).sum::<f32>() / samples.len().max(1) as f32;
    10.0 * (power + 1e-12).log10()
}

/// Tells a voice from the room. The floor follows steady noise such as a fan.
pub struct Detector {
    floor: f32,
}

impl Default for Detector {
    fn default() -> Self {
        Self { floor: -60.0 }
    }
}

impl Detector {
    /// `level` of one frame in decibels below full scale.
    pub fn voiced(&mut self, level: f32) -> bool {
        self.floor = if level < self.floor { level.max(-60.0) } else { self.floor + 0.02 };
        level > self.floor + 9.0
    }
}

/// When to end a piece, in frames.
#[derive(Clone, Copy)]
pub struct Rules {
    /// Shorter pieces wait for a long pause. Longer context reads better.
    pub enough: usize,
    pub pause: usize,
    pub long_pause: usize,
    /// Below the 30 seconds the recognizer hears at once.
    pub most: usize,
}

pub const MEETING: Rules = Rules { enough: 600, pause: 35, long_pause: 100, most: 1_400 };
pub const DICTATION: Rules = Rules { enough: 0, pause: 40, long_pause: 40, most: 1_000 };

pub struct Piece {
    /// Position of the first sample.
    pub start: u64,
    pub audio: Vec<f32>,
}

pub struct Splitter {
    rules: Rules,
    detector: Detector,
    /// Samples consumed so far.
    at: u64,
    audio: Vec<f32>,
    levels: Vec<f32>,
    speaking: bool,
    run: usize,
    quiet: usize,
    rest: Vec<f32>,
}

impl Splitter {
    pub fn new(rules: Rules, at: u64) -> Self {
        Self {
            rules,
            detector: Detector::default(),
            at,
            audio: vec![],
            levels: vec![],
            speaking: false,
            run: 0,
            quiet: 0,
            rest: vec![],
        }
    }

    pub fn push(&mut self, samples: &[f32]) -> Vec<Piece> {
        let mut out = vec![];
        self.rest.extend_from_slice(samples);
        let rest = std::mem::take(&mut self.rest);
        let mut frames = rest.chunks_exact(FRAME);
        for frame in &mut frames {
            out.extend(self.frame(frame));
        }
        self.rest = frames.remainder().to_vec();
        out
    }

    fn frame(&mut self, frame: &[f32]) -> Option<Piece> {
        let level = level(frame);
        let voiced = self.detector.voiced(level);
        self.at += FRAME as u64;
        self.audio.extend_from_slice(frame);
        self.levels.push(level);
        self.run = if voiced { self.run + 1 } else { 0 };
        self.quiet = if voiced { 0 } else { self.quiet + 1 };
        if !self.speaking {
            self.speaking = self.run >= ONSET;
            if self.speaking {
                self.keep(LEAD + ONSET);
            } else if self.levels.len() > 4 * LEAD {
                self.keep(LEAD);
            }
            return None;
        }
        let (length, rules) = (self.levels.len(), self.rules);
        if self.quiet >= rules.long_pause || (self.quiet >= rules.pause && length >= rules.enough) {
            return Some(self.cut(length - self.quiet + LEAD.min(self.quiet), false));
        }
        if length >= rules.most {
            // Nobody paused. Cut at the quietest moment of the last third.
            let from = length - length / 3;
            let quietest = (from..length).min_by(|a, b| self.levels[*a].total_cmp(&self.levels[*b])).unwrap_or(length);
            return Some(self.cut(quietest, true));
        }
        None
    }

    fn cut(&mut self, frames: usize, speaking: bool) -> Piece {
        let start = self.start();
        let left = self.audio.split_off(frames * FRAME);
        let audio = std::mem::replace(&mut self.audio, left);
        self.levels.drain(..frames);
        self.speaking = speaking && self.quiet < self.levels.len();
        if !self.speaking {
            self.keep(LEAD);
        }
        Piece { start, audio }
    }

    fn keep(&mut self, frames: usize) {
        let extra = self.levels.len().saturating_sub(frames);
        self.levels.drain(..extra);
        self.audio.drain(..extra * FRAME);
    }

    fn start(&self) -> u64 {
        self.at - self.audio.len() as u64
    }

    /// Speech that has not ended yet.
    pub fn open(&self) -> Option<&[f32]> {
        self.speaking.then_some(&self.audio)
    }

    /// What is left, which can be two pieces when the last frame fills one.
    pub fn finish(&mut self) -> Vec<Piece> {
        let mut rest = std::mem::take(&mut self.rest);
        let mut out = vec![];
        if !rest.is_empty() {
            rest.resize(FRAME, 0.0);
            out.extend(self.frame(&rest));
        }
        if self.speaking {
            out.push(self.cut(self.levels.len(), false));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Noise at a level in decibels.
    fn noise(seconds: f64, db: f32) -> Vec<f32> {
        let (mut seed, gain) = (1u32, 10f32.powf(db / 20.0) * 3f32.sqrt());
        (0..(seconds * f64::from(RATE)) as usize)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed as f32 / u32::MAX as f32 * 2.0 - 1.0) * gain
            })
            .collect()
    }

    fn split(rules: Rules, parts: &[Vec<f32>]) -> Vec<(f64, f64)> {
        let mut splitter = Splitter::new(rules, 0);
        let mut pieces = vec![];
        for block in parts.concat().chunks(777) {
            pieces.extend(splitter.push(block));
        }
        pieces.extend(splitter.finish());
        let seconds = |samples: u64| samples as f64 / f64::from(RATE);
        pieces.iter().map(|p| (seconds(p.start), seconds(p.start + p.audio.len() as u64))).collect()
    }

    #[test]
    fn two_sentences_become_two_pieces_with_their_times() {
        let pieces = split(DICTATION, &[noise(2.0, -80.0), noise(1.5, -20.0), noise(2.0, -80.0), noise(1.0, -20.0)]);
        assert_eq!(pieces.len(), 2);
        assert!((pieces[0].0 - 1.7).abs() < 0.1 && (pieces[0].1 - 3.8).abs() < 0.1, "{pieces:?}");
        assert!((pieces[1].0 - 5.2).abs() < 0.1 && (pieces[1].1 - 6.5).abs() < 0.1, "{pieces:?}");
    }

    #[test]
    fn meetings_join_short_sentences_but_not_across_a_long_pause() {
        let (say, breath, pause) = (noise(2.0, -25.0), noise(1.0, -75.0), noise(4.0, -75.0));
        let pieces = split(MEETING, &[say.clone(), breath.clone(), say.clone(), breath, say.clone(), pause, say]);
        assert_eq!(pieces.len(), 2, "{pieces:?}");
        assert!(pieces[0].1 > 8.0);
    }

    #[test]
    fn endless_speech_is_cut_at_a_quiet_moment_and_nothing_is_lost() {
        let mut audio = vec![];
        for _ in 0..20 {
            audio.extend([noise(4.6, -20.0), noise(0.1, -35.0)].concat());
        }
        let pieces = split(MEETING, &[audio]);
        assert!(pieces.iter().all(|p| p.1 - p.0 <= 28.0), "{pieces:?}");
        for pair in pieces.windows(2) {
            assert_eq!(pair[0].1, pair[1].0);
            let into = pair[0].1 % 4.7;
            assert!((4.55..=4.7).contains(&into), "cut {into} s into a sentence");
        }
        assert!(pieces.last().unwrap().1 > 93.9);
    }

    #[test]
    fn the_last_words_are_kept_when_they_fill_a_piece() {
        // The last, shorter frame makes this speech exactly as long as a piece may be.
        let rest = MEETING.most as f64 / 50.0 - 24.1 - 0.005;
        let pieces = split(MEETING, &[noise(24.0, -20.0), noise(0.1, -40.0), noise(rest, -20.0)]);
        assert!(pieces.last().unwrap().1 > 27.99, "{pieces:?}");
    }

    #[test]
    fn silence_clicks_and_a_steady_fan_are_not_speech() {
        assert!(split(DICTATION, &[vec![0.0; 160_000]]).is_empty());
        assert!(split(DICTATION, &[noise(1.0, -80.0), noise(0.03, -10.0), noise(1.0, -80.0)]).is_empty());
        let mut detector = Detector::default();
        let voiced: Vec<bool> = noise(40.0, -45.0).chunks(FRAME).map(|f| detector.voiced(level(f))).collect();
        assert!(voiced[1_000..].iter().all(|v| !v));
    }

    #[test]
    fn memory_stays_bounded_while_nobody_speaks() {
        let mut splitter = Splitter::new(MEETING, 0);
        for _ in 0..1_000 {
            splitter.push(&noise(0.5, -80.0));
            assert!(splitter.audio.len() <= (4 * LEAD + 1) * FRAME);
        }
    }
}
