//! Caption building with settings (add-speakers-and-caption-tools D4): words, characters and lines per caption, the
//! longest duration, the pause that always breaks, the longest gap to close, and the text case.
//!
//! Captions always break at sentence ends and at long pauses. A sentence that breaks a limit splits at the clause
//! boundary nearest its middle, else at the word nearest its middle (by characters), again and again until every
//! part passes. The line limit uses the caller's line counter, which measures with the renderer's text layout for
//! the caption style and canvas (so a caption that fits here fits in the export). A single word that breaks a limit
//! on its own gets its own caption and a warning naming it. Then a gap pass closes gaps up to `max_gap_us` (the first
//! caption runs until the next starts), and where two captions overlap the shorter one gives up the overlap.

use serde::{Deserialize, Serialize};

use crate::segment::Segment;
use crate::transcript::Word;

/// Text case of captions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TextCase {
    /// As recognised.
    #[default]
    AsWritten,
    Upper,
    Lower,
    /// Lower case with the first letter of each sentence upper case.
    Sentence,
}

impl TextCase {
    pub fn parse(s: &str) -> Option<TextCase> {
        Some(match s {
            "asWritten" | "as-written" | "none" => TextCase::AsWritten,
            "upper" => TextCase::Upper,
            "lower" => TextCase::Lower,
            "sentence" => TextCase::Sentence,
            _ => return None,
        })
    }
}

/// Caption building settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CaptionOptions {
    /// Most words per caption.
    pub max_words: Option<usize>,
    /// Most characters per caption, spaces included.
    pub max_chars: usize,
    /// Most lines a caption may draw on (needs a line counter).
    pub max_lines: Option<usize>,
    pub max_duration_us: i64,
    /// A silence at least this long always starts a new caption.
    pub pause_us: i64,
    /// Gaps up to this long between captions are closed (0–2 s).
    pub max_gap_us: i64,
    pub case: TextCase,
}

/// Largest `max_gap_us`.
pub const MAX_GAP_LIMIT_US: i64 = 2_000_000;

impl Default for CaptionOptions {
    fn default() -> Self {
        CaptionOptions {
            max_words: None,
            max_chars: 42,
            max_lines: None,
            max_duration_us: 3_500_000,
            pause_us: 600_000,
            max_gap_us: 500_000,
            case: TextCase::AsWritten,
        }
    }
}

/// Built captions and warnings (limits a single word cannot meet).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Built {
    pub captions: Vec<Segment>,
    pub warnings: Vec<String>,
}

fn ends_sentence(w: &str) -> bool {
    w.ends_with(['.', '?', '!', '…']) || w.ends_with('。')
}

fn ends_clause(w: &str) -> bool {
    w.ends_with([',', ';', ':', '—'])
}

fn chars(words: &[Word]) -> usize {
    words.iter().map(|w| w.text.chars().count()).sum::<usize>() + words.len().saturating_sub(1)
}

/// The words in the chosen case; `sentence_start` says whether the first word starts a sentence.
fn cased(words: &[Word], case: TextCase, mut sentence_start: bool) -> Vec<Word> {
    words
        .iter()
        .map(|w| {
            let text = match case {
                TextCase::AsWritten => w.text.clone(),
                TextCase::Upper => w.text.to_uppercase(),
                TextCase::Lower => w.text.to_lowercase(),
                TextCase::Sentence => {
                    let low = w.text.to_lowercase();
                    let t = if sentence_start {
                        let mut c = low.chars();
                        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
                    } else {
                        low
                    };
                    sentence_start = ends_sentence(&w.text);
                    t
                }
            };
            Word { text, ..w.clone() }
        })
        .collect()
}

/// Builds captions from `words`. `lines` counts the lines a caption's words draw on (only called when `max_lines`
/// is set).
pub fn build(words: &[Word], opts: &CaptionOptions, lines: &mut dyn FnMut(&[String]) -> usize) -> Built {
    let words = cased(words, opts.case, true);
    let mut out = Built::default();
    // Hard breaks: sentence ends and long pauses.
    let mut runs: Vec<&[Word]> = Vec::new();
    let mut start = 0;
    for i in 0..words.len() {
        let last = i + 1 == words.len();
        let pause = !last && words[i + 1].start_us - words[i].end_us >= opts.pause_us;
        if last || pause || ends_sentence(&words[i].text) {
            runs.push(&words[start..=i]);
            start = i + 1;
        }
    }
    for run in runs {
        split(run, opts, lines, &mut out);
    }
    close_gaps(&mut out.captions, opts.max_gap_us.clamp(0, MAX_GAP_LIMIT_US));
    out
}

/// Which limit `chunk` breaks, if any.
fn breaks(chunk: &[Word], opts: &CaptionOptions, lines: &mut dyn FnMut(&[String]) -> usize) -> Option<String> {
    if opts.max_words.is_some_and(|m| chunk.len() > m.max(1)) {
        return Some(format!("more than {} words", opts.max_words.unwrap_or(0)));
    }
    if chars(chunk) > opts.max_chars.max(1) {
        return Some(format!("more than {} characters", opts.max_chars));
    }
    if chunk.len() > 1 && chunk[chunk.len() - 1].end_us - chunk[0].start_us > opts.max_duration_us {
        return Some("too long".into());
    }
    if let Some(max) = opts.max_lines {
        let n = lines(&chunk.iter().map(|w| w.text.clone()).collect::<Vec<_>>());
        if n > max.max(1) {
            return Some(format!("more than {max} line{}", if max == 1 { "" } else { "s" }));
        }
    }
    None
}

fn push(chunk: &[Word], out: &mut Built) {
    out.captions.push(Segment {
        text: chunk.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "),
        start_us: chunk[0].start_us,
        end_us: chunk[chunk.len() - 1].end_us,
        words: chunk.to_vec(),
    });
}

fn split(chunk: &[Word], opts: &CaptionOptions, lines: &mut dyn FnMut(&[String]) -> usize, out: &mut Built) {
    if chunk.is_empty() {
        return;
    }
    let Some(why) = breaks(chunk, opts, lines) else {
        push(chunk, out);
        return;
    };
    if chunk.len() == 1 {
        out.warnings.push(format!("the word \"{}\" alone is {why}; it has a caption of its own", chunk[0].text));
        push(chunk, out);
        return;
    }
    // Split after index `k` (1..len): the clause end nearest the middle, else the word nearest the middle.
    let total = chars(chunk) as f64;
    let mut before = 0usize;
    let mut best_clause: Option<(f64, usize)> = None;
    let mut best_word: Option<(f64, usize)> = None;
    for k in 1..chunk.len() {
        before += chunk[k - 1].text.chars().count() + usize::from(k > 1);
        let d = (before as f64 - total / 2.0).abs();
        if best_word.is_none_or(|(b, _)| d < b) {
            best_word = Some((d, k));
        }
        if ends_clause(&chunk[k - 1].text) && best_clause.is_none_or(|(b, _)| d < b) {
            best_clause = Some((d, k));
        }
    }
    let k = best_clause.or(best_word).map_or(chunk.len() / 2, |(_, k)| k);
    split(&chunk[..k], opts, lines, out);
    split(&chunk[k..], opts, lines, out);
}

/// Closes gaps of at most `max_gap` (the earlier caption runs until the next starts); where captions overlap, the
/// shorter one gives up the overlap.
pub fn close_gaps(caps: &mut [Segment], max_gap: i64) {
    for i in 1..caps.len() {
        let (a, b) = caps.split_at_mut(i);
        let (cur, next) = (&mut a[i - 1], &mut b[0]);
        let gap = next.start_us - cur.end_us;
        if gap >= 0 {
            if gap <= max_gap {
                cur.end_us = next.start_us;
            }
        } else if cur.end_us - cur.start_us <= next.end_us - next.start_us {
            cur.end_us = next.start_us.max(cur.start_us);
        } else {
            next.start_us = cur.end_us.min(next.end_us);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(t: &str, s: f64, e: f64) -> Word {
        Word { text: t.into(), start_us: (s * 1e6) as i64, end_us: (e * 1e6) as i64, confidence: 1.0 }
    }

    fn texts(b: &Built) -> Vec<&str> {
        b.captions.iter().map(|c| c.text.as_str()).collect()
    }

    fn none(_: &[String]) -> usize {
        1
    }

    #[test]
    fn sentences_and_pauses_always_break() {
        let words = vec![
            w("Hello", 0.0, 0.4),
            w("there.", 0.4, 0.8),
            w("This", 0.9, 1.1),
            w("is", 1.1, 1.2),
            w("after", 3.0, 3.3),
        ];
        let b = build(&words, &CaptionOptions::default(), &mut none);
        assert_eq!(texts(&b), ["Hello there.", "This is", "after"]);
        assert!(b.warnings.is_empty());
    }

    #[test]
    fn long_sentences_split_at_clauses_then_near_the_middle() {
        let s = "We went to the market, bought fresh bread and cheese, then walked home slowly.";
        let words: Vec<Word> =
            s.split(' ').enumerate().map(|(i, t)| w(t, i as f64 * 0.2, i as f64 * 0.2 + 0.18)).collect();
        let opts = CaptionOptions { max_chars: 32, max_duration_us: 60_000_000, ..CaptionOptions::default() };
        let b = build(&words, &opts, &mut none);
        assert_eq!(texts(&b), ["We went to the market,", "bought fresh bread and cheese,", "then walked home slowly."]);
        let opts = CaptionOptions { max_words: Some(3), max_duration_us: 60_000_000, ..CaptionOptions::default() };
        let b = build(&words, &opts, &mut none);
        assert!(b.captions.iter().all(|c| c.words.len() <= 3), "{:?}", texts(&b));
        assert_eq!(b.captions.iter().map(|c| c.words.len()).sum::<usize>(), words.len());
    }

    #[test]
    fn the_line_counter_limits_lines() {
        let words: Vec<Word> = (0..12).map(|i| w("word", i as f64 * 0.2, i as f64 * 0.2 + 0.18)).collect();
        // Three words per line.
        let mut lines = |ws: &[String]| ws.len().div_ceil(3);
        let opts =
            CaptionOptions { max_lines: Some(2), max_chars: 500, max_duration_us: 60_000_000, ..Default::default() };
        let b = build(&words, &opts, &mut lines);
        assert!(b.captions.iter().all(|c| c.words.len() <= 6), "{:?}", texts(&b));
        assert_eq!(b.captions.len(), 2);
    }

    #[test]
    fn a_word_longer_than_the_limit_gets_its_own_caption_and_a_warning() {
        let words = vec![w("a", 0.0, 0.1), w("extraordinarily", 0.1, 0.9), w("b", 0.9, 1.0)];
        let opts = CaptionOptions { max_chars: 8, ..CaptionOptions::default() };
        let b = build(&words, &opts, &mut none);
        assert_eq!(texts(&b), ["a", "extraordinarily", "b"]);
        assert_eq!(b.warnings.len(), 1);
        assert!(b.warnings[0].contains("\"extraordinarily\""), "{:?}", b.warnings);
    }

    #[test]
    fn short_gaps_close_and_overlaps_go_to_the_longer_caption() {
        let words = vec![w("One.", 0.0, 1.0), w("Two.", 1.3, 2.0), w("Three.", 3.0, 3.5)];
        let b = build(&words, &CaptionOptions::default(), &mut none);
        assert_eq!(b.captions[0].end_us, 1_300_000, "0.3 s gap closed");
        assert_eq!(b.captions[1].end_us, 2_000_000, "1 s gap kept");
        let opts = CaptionOptions { max_gap_us: 0, ..CaptionOptions::default() };
        assert_eq!(build(&words, &opts, &mut none).captions[0].end_us, 1_000_000);
        let mut caps = vec![
            Segment { text: "a".into(), start_us: 0, end_us: 2_000_000, words: vec![] },
            Segment { text: "b".into(), start_us: 1_500_000, end_us: 2_000_000, words: vec![] },
        ];
        close_gaps(&mut caps, 500_000);
        // The second is shorter: it gives up the overlap.
        assert_eq!((caps[1].start_us, caps[0].end_us), (2_000_000, 2_000_000));
    }

    #[test]
    fn case_applies_to_text_and_words() {
        let words = vec![w("hello", 0.0, 0.4), w("THERE.", 0.4, 0.8), w("next", 0.9, 1.2)];
        let up = build(&words, &CaptionOptions { case: TextCase::Upper, ..Default::default() }, &mut none);
        assert_eq!(texts(&up), ["HELLO THERE.", "NEXT"]);
        let s = build(&words, &CaptionOptions { case: TextCase::Sentence, ..Default::default() }, &mut none);
        assert_eq!(texts(&s), ["Hello there.", "Next"]);
        assert_eq!(s.captions[0].words[1].text, "there.");
        assert_eq!(TextCase::parse("lower"), Some(TextCase::Lower));
        assert_eq!(TextCase::parse("title"), None);
    }
}
