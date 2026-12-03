//! Word times that follow the voice (add-transcript-editing, design.md R7 and D9): the recogniser's word times can lag
//! the speech by a few hundred milliseconds, so a cut planned on them takes the start of the next word with it. Each
//! recognition window's words are moved by the one lag that puts the most of their time on voice in the window's
//! audio, found from the 10 ms loudness levels. Words keep their order, text and length.

use crate::cuts::Envelope;
use crate::transcript::Word;

/// The furthest the words of a window are moved to meet the voice (either way).
pub const MAX_LAG_US: i64 = 600_000;
/// Steps of the lag search.
const LAG_STEP_US: i64 = 10_000;
/// A cell is voice when it is this many dB above the noise floor.
pub const VOICE_ABOVE_FLOOR_DB: f32 = 12.0;
/// A lag is used only when it puts at least this much more of the words' time on voice than no lag does.
pub const MIN_GAIN: f64 = 0.15;

/// How far (µs, + = later) the words must move so that their times cover the voice in `env` best. The share of word
/// time on voice cells is computed for every lag from −[`MAX_LAG_US`] to +[`MAX_LAG_US`] in 10 ms steps; the best lag
/// is used when it gains at least [`MIN_GAIN`] over no lag (ties go to the smaller lag). Voice is a cell
/// [`VOICE_ABOVE_FLOOR_DB`] above the noise floor (the 10th percentile of the cells). Returns 0 when the levels show no
/// clear voice (flat, all voice or missing) or there are no words.
pub fn lag(env: &Envelope, words: &[Word]) -> i64 {
    if words.is_empty() || env.db.is_empty() {
        return 0;
    }
    let cell = env.cell_us.max(1);
    let mut levels = env.db.clone();
    levels.sort_by(f32::total_cmp);
    let floor = levels[levels.len() / 10];
    let voice: Vec<bool> = env.db.iter().map(|d| *d > floor + VOICE_ABOVE_FLOOR_DB).collect();
    if !voice.contains(&true) || voice.iter().all(|v| *v) {
        return 0;
    }
    let spans: Vec<(i64, i64)> = words.iter().map(|w| (w.start_us.min(w.end_us), w.end_us.max(w.start_us))).collect();
    // Share of the words' cells that are voice when every word moves by `lag`.
    let share = |lag: i64| {
        let (mut on, mut all) = (0u64, 0u64);
        for (a, b) in &spans {
            let (ca, cb) = ((a + lag).max(0) / cell, (b + lag).max(0) / cell);
            for c in ca..cb.max(ca + 1) {
                all += 1;
                if voice.get(c as usize).copied().unwrap_or(false) {
                    on += 1;
                }
            }
        }
        if all == 0 { 0.0 } else { on as f64 / all as f64 }
    };
    let none = share(0);
    let mut best = (0, none);
    for step in 1..=(MAX_LAG_US / LAG_STEP_US) {
        for l in [-step * LAG_STEP_US, step * LAG_STEP_US] {
            let s = share(l);
            if s > best.1 + 1e-9 {
                best = (l, s);
            }
        }
    }
    if best.1 - none >= MIN_GAIN { best.0 } else { 0 }
}

/// Moves `words` (times from the start of `samples`, 16 kHz mono) by their [`lag`] against the samples' levels, never
/// before 0. The lag is measured on the words as `finish` times them (the recogniser's end times are provisional
/// until then). Returns the lag applied.
pub fn align_to_voice(words: &mut [Word], samples: &[f32], finish: impl Fn(&mut [Word])) -> i64 {
    let env = Envelope::from_samples(samples);
    let mut timed = words.to_vec();
    finish(&mut timed);
    let l = lag(&env, &timed);
    if l != 0 {
        for w in words.iter_mut() {
            w.start_us = (w.start_us + l).max(0);
            w.end_us = (w.end_us + l).max(w.start_us);
        }
    }
    l
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(start: f64, end: f64) -> Word {
        Word { text: "w".into(), start_us: (start * 1e6) as i64, end_us: (end * 1e6) as i64, confidence: 1.0 }
    }

    /// 10 ms levels: room noise at −60 dB, voice at −20 dB over `voiced` (seconds).
    fn levels(seconds: f64, voiced: &[(f64, f64)]) -> Envelope {
        let n = (seconds * 100.0) as usize;
        let db = (0..n)
            .map(|c| {
                let t = c as f64 / 100.0 + 0.005;
                if voiced.iter().any(|(a, b)| t >= *a && t < *b) { -20.0 } else { -60.0 }
            })
            .collect();
        Envelope { cell_us: 10_000, db }
    }

    const VOICE: [(f64, f64); 4] = [(1.0, 1.4), (1.8, 2.3), (2.7, 3.1), (3.5, 4.0)];

    #[test]
    fn words_that_lag_the_voice_move_back_onto_it() {
        let env = levels(6.0, &VOICE);
        let late: Vec<Word> = VOICE.iter().map(|(a, b)| word(a + 0.35, b + 0.35)).collect();
        assert_eq!(lag(&env, &late), -350_000);
        let early: Vec<Word> = VOICE.iter().map(|(a, b)| word(a - 0.2, b - 0.2)).collect();
        assert_eq!(lag(&env, &early), 200_000);
    }

    #[test]
    fn words_on_the_voice_stay() {
        let env = levels(6.0, &VOICE);
        let on: Vec<Word> = VOICE.iter().map(|(a, b)| word(*a, *b)).collect();
        assert_eq!(lag(&env, &on), 0);
        // A small offset gains too little to move anything.
        let near: Vec<Word> = VOICE.iter().map(|(a, b)| word(a + 0.03, b + 0.03)).collect();
        assert_eq!(lag(&env, &near), 0);
    }

    #[test]
    fn flat_or_missing_levels_move_nothing() {
        let late: Vec<Word> = VOICE.iter().map(|(a, b)| word(a + 0.35, b + 0.35)).collect();
        assert_eq!(lag(&levels(6.0, &[]), &late), 0);
        assert_eq!(lag(&levels(6.0, &[(0.0, 6.0)]), &late), 0);
        assert_eq!(lag(&Envelope { cell_us: 10_000, db: vec![] }, &late), 0);
        assert_eq!(lag(&levels(6.0, &VOICE), &[]), 0);
    }

    #[test]
    fn aligning_samples_moves_every_word_and_keeps_lengths() {
        // 16 kHz: a tone where VOICE says, silence elsewhere.
        let mut s = vec![0.0f32; 16_000 * 6];
        for (a, b) in VOICE {
            for (i, v) in s.iter_mut().enumerate().take((b * 16_000.0) as usize).skip((a * 16_000.0) as usize) {
                *v = 0.1 * (i as f32 * 0.2).sin();
            }
        }
        let mut words: Vec<Word> = VOICE.iter().map(|(a, b)| word(a + 0.4, b + 0.4)).collect();
        let lens: Vec<i64> = words.iter().map(|w| w.end_us - w.start_us).collect();
        assert_eq!(align_to_voice(&mut words, &s, |_| {}), -400_000);
        for (w, (a, _)) in words.iter().zip(VOICE) {
            assert!((w.start_us - (a * 1e6) as i64).abs() <= 1, "{w:?}");
        }
        assert_eq!(words.iter().map(|w| w.end_us - w.start_us).collect::<Vec<_>>(), lens);
    }
}
