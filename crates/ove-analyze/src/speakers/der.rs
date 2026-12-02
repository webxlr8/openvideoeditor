//! Diarization error rate (DER): the share of reference speech time that is missed, falsely found or given to the
//! wrong speaker, under the best one-to-one mapping of found speakers to reference speakers. Scored on a 10 ms grid;
//! time within `collar` of a reference speaker change is not scored (the common 0.25 s collar).

use super::assign;

/// A labelled stretch: start, end (microseconds) and speaker.
pub type Turn = (i64, i64, String);

/// The parts of a DER, in seconds of reference speech.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Der {
    pub scored_s: f64,
    pub missed_s: f64,
    pub false_alarm_s: f64,
    pub confusion_s: f64,
}

impl Der {
    /// (missed + false alarm + confusion) / scored reference speech.
    pub fn rate(&self) -> f64 {
        if self.scored_s <= 0.0 { 0.0 } else { (self.missed_s + self.false_alarm_s + self.confusion_s) / self.scored_s }
    }
}

const STEP_US: i64 = 10_000;

fn grid(turns: &[Turn], cells: usize, names: &mut Vec<String>) -> Vec<Option<usize>> {
    let mut g = vec![None; cells];
    for (a, b, s) in turns {
        let id = match names.iter().position(|n| n == s) {
            Some(i) => i,
            None => {
                names.push(s.clone());
                names.len() - 1
            }
        };
        let (lo, hi) = ((*a / STEP_US).max(0) as usize, ((*b / STEP_US).max(0) as usize).min(cells));
        for c in g.iter_mut().take(hi).skip(lo) {
            *c = Some(id);
        }
    }
    g
}

/// Scores `found` against `reference`.
pub fn score(reference: &[Turn], found: &[Turn], collar_us: i64) -> Der {
    let end = reference.iter().chain(found).map(|t| t.1).max().unwrap_or(0);
    let cells = (end / STEP_US + 1) as usize;
    let (mut rn, mut fnames) = (Vec::new(), Vec::new());
    let r = grid(reference, cells, &mut rn);
    let f = grid(found, cells, &mut fnames);
    let mut skip = vec![false; cells];
    let c = (collar_us / STEP_US) as usize;
    for i in 1..cells {
        if r[i] != r[i - 1] {
            for s in skip.iter_mut().take((i + c).min(cells)).skip(i.saturating_sub(c)) {
                *s = true;
            }
        }
    }
    let mut overlap = vec![vec![0.0f64; rn.len()]; fnames.len()];
    for i in 0..cells {
        if let (false, Some(a), Some(b)) = (skip[i], r[i], f[i]) {
            overlap[b][a] += 1.0;
        }
    }
    let map = assign::maximize(&overlap);
    let step = STEP_US as f64 / 1e6;
    let mut d = Der { scored_s: 0.0, missed_s: 0.0, false_alarm_s: 0.0, confusion_s: 0.0 };
    for i in 0..cells {
        if skip[i] {
            continue;
        }
        match (r[i], f[i]) {
            (Some(a), Some(b)) => {
                d.scored_s += step;
                if map[b] != Some(a) {
                    d.confusion_s += step;
                }
            }
            (Some(_), None) => {
                d.scored_s += step;
                d.missed_s += step;
            }
            (None, Some(_)) => d.false_alarm_s += step,
            (None, None) => {}
        }
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(a: f64, b: f64, s: &str) -> Turn {
        ((a * 1e6) as i64, (b * 1e6) as i64, s.into())
    }

    #[test]
    fn perfect_and_renamed_labels_score_zero() {
        let r = vec![t(0.0, 5.0, "A"), t(5.0, 10.0, "B")];
        assert_eq!(score(&r, &r, 0).rate(), 0.0);
        let f = vec![t(0.0, 5.0, "x"), t(5.0, 10.0, "y")];
        assert_eq!(score(&r, &f, 0).rate(), 0.0);
    }

    #[test]
    fn misses_false_alarms_and_confusion_add_up() {
        let r = vec![t(0.0, 5.0, "A"), t(5.0, 10.0, "B")];
        // 1 s missed at the start, 1 s of B called A, 1 s of speech found after the end.
        let f = vec![t(1.0, 6.0, "x"), t(6.0, 10.0, "y"), t(10.0, 11.0, "y")];
        let d = score(&r, &f, 0);
        assert!((d.scored_s - 10.0).abs() < 0.02);
        assert!((d.missed_s - 1.0).abs() < 0.02);
        assert!((d.confusion_s - 1.0).abs() < 0.02);
        assert!((d.false_alarm_s - 1.0).abs() < 0.02);
        assert!((d.rate() - 0.3).abs() < 0.01);
        // A 0.25 s collar forgives the boundary's half second either side.
        let d = score(&r, &f, 250_000);
        assert!(d.scored_s < 10.0);
    }
}
