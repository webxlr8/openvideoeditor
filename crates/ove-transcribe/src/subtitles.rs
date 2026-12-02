//! Subtitle files (add-speakers-and-caption-tools D5): an SRT and WebVTT reader and writer of our own.
//!
//! Reading: blocks separated by blank lines; an optional cue number (SRT) or cue id (WebVTT); a time line
//! `start --> end` with times as `HH:MM:SS.mmm` or `MM:SS.mmm` (hours may pass 99), `.` or `,` before the
//! milliseconds, and WebVTT cue settings after the end time ignored; then the text lines. Markup tags (`<i>`, `<b>`,
//! `<c.x>`, `<v Name>`, timestamps `<00:01.000>`, `{\an8}`) are removed and HTML entities decoded. WebVTT `NOTE`,
//! `STYLE` and `REGION` blocks are skipped. Encoding: a byte-order mark (UTF-8, UTF-16 LE/BE) is honoured, else
//! UTF-8, else Windows-1252. A time line that cannot be read fails the whole file with its line number.
//!
//! Writing: SRT (`HH:MM:SS,mmm`, numbered cues, CRLF) or WebVTT (`WEBVTT` header, `HH:MM:SS.mmm`), optionally with
//! WebVTT word timestamps (`<00:00:01.200>word`).

use std::fmt::Write as _;

/// One cue: start and end in microseconds, and its text (lines joined with `\n`).
#[derive(Debug, Clone, PartialEq)]
pub struct Cue {
    pub start_us: i64,
    pub end_us: i64,
    pub text: String,
    /// Word timings (absolute microseconds) for WebVTT word timestamps; empty when unknown.
    pub words: Vec<(String, i64, i64)>,
}

/// Subtitle file kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Srt,
    Vtt,
}

impl Format {
    pub fn parse(s: &str) -> Option<Format> {
        match s.to_ascii_lowercase().trim_start_matches('.') {
            "srt" => Some(Format::Srt),
            "vtt" | "webvtt" => Some(Format::Vtt),
            _ => None,
        }
    }

    /// From a file name's extension.
    pub fn of_path(p: &std::path::Path) -> Option<Format> {
        p.extension().and_then(|e| e.to_str()).and_then(Format::parse)
    }

    pub fn extension(self) -> &'static str {
        match self {
            Format::Srt => "srt",
            Format::Vtt => "vtt",
        }
    }
}

/// Why a file cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    #[error("line {line}: the time line \"{text}\" cannot be read (expected HH:MM:SS,mmm --> HH:MM:SS,mmm)")]
    BadTime { line: usize, text: String },
    #[error("line {line}: the cue ends before it starts")]
    Backwards { line: usize },
    #[error("the file has no cues")]
    Empty,
}

impl ParseError {
    pub fn code(&self) -> &'static str {
        match self {
            ParseError::BadTime { .. } | ParseError::Backwards { .. } => "subtitles.badTime",
            ParseError::Empty => "subtitles.empty",
        }
    }
}

/// Windows-1252 characters for bytes 0x80–0x9F (others map to Latin-1).
const CP1252: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’',
    '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

/// Text of a subtitle file's bytes: byte-order mark, else UTF-8, else Windows-1252.
pub fn decode(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    let utf16 = |rest: &[u8], le: bool| {
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) })
            .collect();
        String::from_utf16_lossy(&units)
    };
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(rest, true);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(rest, false);
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes
            .iter()
            .map(|&b| if (0x80..0xA0).contains(&b) { CP1252[(b - 0x80) as usize] } else { b as char })
            .collect(),
    }
}

/// `HH:MM:SS.mmm`, `MM:SS.mmm` (`.` or `,`); hours may have any number of digits.
fn parse_time(s: &str) -> Option<i64> {
    let s = s.trim();
    let (hms, frac) = s.rsplit_once(['.', ','])?;
    if frac.is_empty() || frac.len() > 3 || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let ms: i64 = format!("{frac:0<3}").parse().ok()?;
    let parts: Vec<&str> = hms.split(':').collect();
    let num = |p: &str| -> Option<i64> {
        (!p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())).then(|| p.parse().ok()).flatten()
    };
    let (h, m, sec) = match parts.as_slice() {
        [h, m, s] => (num(h)?, num(m)?, num(s)?),
        [m, s] => (0, num(m)?, num(s)?),
        _ => return None,
    };
    if m >= 60 || sec >= 60 {
        return None;
    }
    Some(((h * 3600 + m * 60 + sec) * 1000 + ms) * 1000)
}

/// The cue text without markup, with entities decoded.
pub fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '<' => {
                // A tag runs to the next '>'; a lone '<' stays.
                let rest: String = chars.clone().collect();
                if let Some(end) = rest.find('>') {
                    for _ in 0..=end {
                        chars.next();
                    }
                } else {
                    out.push(c);
                }
            }
            '{' if chars.peek() == Some(&'\\') => {
                let rest: String = chars.clone().collect();
                if let Some(end) = rest.find('}') {
                    for _ in 0..=end {
                        chars.next();
                    }
                } else {
                    out.push(c);
                }
            }
            '&' => {
                let rest: String = chars.clone().take(10).collect();
                match rest.find(';').map(|e| (&rest[..e], e)) {
                    Some((name, e)) => match entity(name) {
                        Some(ch) => {
                            out.push(ch);
                            for _ in 0..=e {
                                chars.next();
                            }
                        }
                        None => out.push(c),
                    },
                    None => out.push(c),
                }
            }
            _ => out.push(c),
        }
    }
    out.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

fn entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "lrm" => '\u{200e}',
        "rlm" => '\u{200f}',
        _ => {
            let n = name.strip_prefix('#')?;
            let v = match n.strip_prefix(['x', 'X']) {
                Some(h) => u32::from_str_radix(h, 16).ok()?,
                None => n.parse().ok()?,
            };
            char::from_u32(v)?
        }
    })
}

/// Reads an SRT or WebVTT file's text (either format is accepted whatever the extension).
pub fn parse(text: &str) -> Result<Vec<Cue>, ParseError> {
    let text = text.trim_start_matches('\u{feff}');
    let lines: Vec<&str> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    let mut cues = Vec::new();
    let mut i = 0;
    // A WebVTT header block (WEBVTT and anything until the first blank line).
    if lines.first().is_some_and(|l| l.starts_with("WEBVTT")) {
        while i < lines.len() && !lines[i].trim().is_empty() {
            i += 1;
        }
    }
    while i < lines.len() {
        while i < lines.len() && lines[i].trim().is_empty() {
            i += 1;
        }
        if i >= lines.len() {
            break;
        }
        let start = i;
        while i < lines.len() && !lines[i].trim().is_empty() {
            i += 1;
        }
        let block = &lines[start..i];
        let first = block[0].trim();
        if first.starts_with("NOTE") || first == "STYLE" || first == "REGION" {
            continue;
        }
        // The time line is the first or the second line (after a cue number or id).
        let at = if block[0].contains("-->") { 0 } else { 1 };
        let Some(time_line) = block.get(at) else {
            return Err(ParseError::BadTime { line: start + 1, text: block[0].to_string() });
        };
        let line_no = start + at + 1;
        let bad = || ParseError::BadTime { line: line_no, text: time_line.trim().to_string() };
        let (a, b) = time_line.split_once("-->").ok_or_else(bad)?;
        let b = b.split_whitespace().next().unwrap_or("");
        let (s, e) = (parse_time(a).ok_or_else(bad)?, parse_time(b).ok_or_else(bad)?);
        if e < s {
            return Err(ParseError::Backwards { line: line_no });
        }
        let body = clean(&block[at + 1..].join("\n"));
        cues.push(Cue { start_us: s, end_us: e, text: body, words: Vec::new() });
    }
    if cues.is_empty() {
        return Err(ParseError::Empty);
    }
    Ok(cues)
}

/// `HH:MM:SS<sep>mmm`, rounded to the millisecond.
pub fn time(us: i64, sep: char) -> String {
    let ms = (us.max(0) + 500) / 1000;
    let (h, rest) = (ms / 3_600_000, ms % 3_600_000);
    format!("{h:02}:{:02}:{:02}{sep}{:03}", rest / 60_000, (rest / 1000) % 60, rest % 1000)
}

fn escape_vtt(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Writes cues as SRT or WebVTT. `word_times` adds WebVTT word timestamps where cues have word timings.
pub fn write(cues: &[Cue], format: Format, word_times: bool) -> String {
    let mut out = String::new();
    match format {
        Format::Srt => {
            for (n, c) in cues.iter().enumerate() {
                let _ = write!(out, "{}\r\n{} --> {}\r\n", n + 1, time(c.start_us, ','), time(c.end_us, ','));
                for l in c.text.lines() {
                    let _ = write!(out, "{l}\r\n");
                }
                out.push_str("\r\n");
            }
        }
        Format::Vtt => {
            out.push_str("WEBVTT\n\n");
            for c in cues {
                let _ = writeln!(out, "{} --> {}", time(c.start_us, '.'), time(c.end_us, '.'));
                if word_times && !c.words.is_empty() {
                    let mut line = String::new();
                    for (k, (w, s, _)) in c.words.iter().enumerate() {
                        if k > 0 {
                            line.push(' ');
                            // The first word starts with the cue; later ones carry their own time.
                            let _ = write!(line, "<{}>", time(*s, '.'));
                        }
                        line.push_str(&escape_vtt(w));
                    }
                    let _ = writeln!(out, "{line}");
                } else {
                    for l in c.text.lines() {
                        let _ = writeln!(out, "{}", escape_vtt(l));
                    }
                }
                out.push('\n');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_in_every_accepted_shape() {
        assert_eq!(parse_time("00:00:01,500"), Some(1_500_000));
        assert_eq!(parse_time("01:02:03.004"), Some(3_723_004_000));
        assert_eq!(parse_time("02:03.4"), Some(123_400_000));
        assert_eq!(parse_time("123:00:00.000"), Some(442_800_000_000), "hours above 99");
        for bad in ["", "1:2", "00:61:00,000", "aa:00:00,000", "00:00:00,0000", "00:00:00,"] {
            assert_eq!(parse_time(bad), None, "{bad}");
        }
        assert_eq!(time(442_800_001_499, ','), "123:00:00,001");
        assert_eq!(time(1_234_567, '.'), "00:00:01.235");
    }

    #[test]
    fn markup_is_removed_and_entities_decoded() {
        assert_eq!(clean("<i>Hello</i> <b>there</b> &amp; you"), "Hello there & you");
        assert_eq!(clean("<v Ann>Hi</v> <c.yellow>now</c>"), "Hi now");
        assert_eq!(clean("{\\an8}Top &lt;3 &#233;t&#xe9;"), "Top <3 été");
        assert_eq!(clean("a < b & c"), "a < b & c");
        assert_eq!(clean("one<00:00:01.000> two"), "one two");
    }

    #[test]
    fn srt_and_vtt_parse_with_ids_settings_and_notes() {
        let srt = "1\r\n00:00:01,000 --> 00:00:02,500\r\nHello\r\nworld\r\n\r\n2\r\n00:00:03,000 --> 00:00:04,000\r\n<i>Bye</i>\r\n";
        let c = parse(srt).unwrap();
        assert_eq!(c.len(), 2);
        assert_eq!((c[0].start_us, c[0].end_us, c[0].text.as_str()), (1_000_000, 2_500_000, "Hello\nworld"));
        assert_eq!(c[1].text, "Bye");
        let vtt = "WEBVTT - title\nKind: captions\n\nNOTE a comment\nmore\n\nSTYLE\n::cue { color: red }\n\nintro\n00:01.000 --> 00:02.000 align:start position:10%\nHi\n\n00:00:03.000 --> 00:00:04.000\nThere\n";
        let c = parse(vtt).unwrap();
        assert_eq!(c.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["Hi", "There"]);
        assert_eq!(c[0].start_us, 1_000_000);
    }

    #[test]
    fn a_broken_time_line_names_its_line() {
        let srt = "1\n00:00:01,000 --> 00:00:02,000\nok\n\n2\n00:00:0x,000 --> 00:00:04,000\nbroken\n";
        let e = parse(srt).unwrap_err();
        assert_eq!(e, ParseError::BadTime { line: 6, text: "00:00:0x,000 --> 00:00:04,000".into() });
        assert!(e.to_string().starts_with("line 6:"));
        assert_eq!(parse("\n\n").unwrap_err(), ParseError::Empty);
        assert_eq!(parse("1\n00:00:05,000 --> 00:00:04,000\nx\n").unwrap_err(), ParseError::Backwards { line: 2 });
    }

    #[test]
    fn encodings_are_detected() {
        assert_eq!(decode(b"\xEF\xBB\xBFcaf\xC3\xA9"), "café");
        assert_eq!(decode("café".as_bytes()), "café");
        assert_eq!(decode(b"caf\xE9 \x93hi\x94 \x80"), "café “hi” €");
        let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain("é!".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        assert_eq!(decode(&utf16), "é!");
    }

    #[test]
    fn writing_and_reading_round_trips_to_the_millisecond() {
        let cues = vec![
            Cue { start_us: 1_000_400, end_us: 2_500_000, text: "Hello & you".into(), words: vec![] },
            Cue {
                start_us: 3_600_000_000,
                end_us: 3_601_250_000,
                text: "two\nlines".into(),
                words: vec![
                    ("two".into(), 3_600_000_000, 3_600_500_000),
                    ("lines".into(), 3_600_600_000, 3_601_000_000),
                ],
            },
        ];
        for f in [Format::Srt, Format::Vtt] {
            let back = parse(&write(&cues, f, false)).unwrap();
            assert_eq!(back.len(), 2);
            assert_eq!(back[0].start_us, 1_000_000, "{f:?} rounds to the millisecond");
            assert_eq!(back[1].start_us, 3_600_000_000);
            assert_eq!(back[1].end_us, 3_601_250_000);
            assert_eq!(back[1].text, "two\nlines");
            assert_eq!(back[0].text, "Hello & you");
        }
        // WebVTT escapes what would read as markup.
        let lt = vec![Cue { start_us: 0, end_us: 1_000_000, text: "a <b> & c".into(), words: vec![] }];
        assert_eq!(parse(&write(&lt, Format::Vtt, false)).unwrap()[0].text, "a <b> & c");
        let vtt = write(&cues, Format::Vtt, true);
        assert!(vtt.contains("two <01:00:00.600>lines"), "{vtt}");
        assert_eq!(parse(&vtt).unwrap()[1].text, "two lines");
        assert!(write(&cues, Format::Srt, false).starts_with("1\r\n00:00:01,000 --> 00:00:02,500\r\n"));
    }
}
