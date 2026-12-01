//! Per-word styles (`textSpans`, add-viewer-interaction-and-text-fills design D8): a word index range with any of a
//! colour, weight, style, background colour and scale. Text items count the words of `textContent`, captions the
//! words of the caption text (across its segments). Word animations still apply: a span changes the style, an
//! animation the timing and motion.

use serde_json::{Map, Value};

use crate::text::parse_color;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WordSpan {
    /// First and last word index (0-based, inclusive).
    pub from: usize,
    pub to: usize,
    pub color: Option<[u8; 4]>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub background: Option<[u8; 4]>,
    pub scale: Option<f32>,
}

impl WordSpan {
    pub fn covers(&self, word: usize) -> bool {
        self.from <= word && word <= self.to
    }
}

/// The item's spans, in order (a later span wins where two cover one word). Malformed entries are skipped.
pub fn parse(fields: &Map<String, Value>) -> Vec<WordSpan> {
    let Some(list) = fields.get("textSpans").and_then(Value::as_array) else { return Vec::new() };
    list.iter()
        .filter_map(|s| {
            let from = s.get("from")?.as_u64()? as usize;
            let to = s.get("to").and_then(Value::as_u64).map_or(from, |t| t as usize);
            let color = |k: &str| s.get(k).and_then(Value::as_str).and_then(parse_color);
            Some(WordSpan {
                from,
                to,
                color: color("color"),
                bold: s.get("fontWeight").map(|w| crate::fonts::weight_of(Some(w)) >= 600),
                italic: s.get("fontStyle").and_then(Value::as_str).map(|v| v == "italic"),
                background: color("backgroundColor"),
                scale: s.get("scale").and_then(Value::as_f64).map(|v| v.clamp(0.1, 10.0) as f32),
            })
        })
        .collect()
}

/// The style of word `index`: the spans covering it merged in order (`None` when none does).
pub fn style_of(spans: &[WordSpan], index: usize) -> Option<WordSpan> {
    let mut out: Option<WordSpan> = None;
    for s in spans.iter().filter(|s| s.covers(index)) {
        let base = out.get_or_insert(WordSpan {
            from: index,
            to: index,
            color: None,
            bold: None,
            italic: None,
            background: None,
            scale: None,
        });
        base.color = s.color.or(base.color);
        base.bold = s.bold.or(base.bold);
        base.italic = s.italic.or(base.italic);
        base.background = s.background.or(base.background);
        base.scale = s.scale.or(base.scale);
    }
    out
}

/// The caption-text index of the first word of the segment active at `rel_us` (0 without segments): the words of
/// the segments before it.
pub fn segment_offset(fields: &Map<String, Value>, rel_us: ove_core::time::Micros) -> usize {
    let Some(segs) = fields.get("captionSegments").and_then(Value::as_array) else { return 0 };
    let mut offset = 0;
    for s in segs {
        let t = |k: &str| s.get(k).and_then(ove_core::time::json_to_micros);
        if let (Some(a), Some(b)) = (t("startTime"), t("endTime"))
            && rel_us >= a
            && rel_us < b
        {
            return offset;
        }
        offset += match s.get("wordTimings").and_then(Value::as_array).filter(|w| !w.is_empty()) {
            Some(w) => w.len(),
            None => s.get("text").and_then(Value::as_str).map_or(0, |t| t.split_whitespace().count()),
        };
    }
    offset
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn spans_merge_in_order() {
        let f = json!({"textSpans": [{"from": 0, "to": 2, "color": "#ff0000", "scale": 2},
            {"from": 1, "to": 1, "color": "#00ff00", "fontWeight": 800, "fontStyle": "italic"}, {"to": 3}]});
        let spans = parse(f.as_object().unwrap());
        assert_eq!(spans.len(), 2, "a span without `from` is skipped");
        let w1 = style_of(&spans, 1).unwrap();
        assert_eq!(
            (w1.color, w1.bold, w1.italic, w1.scale),
            (Some([0, 255, 0, 255]), Some(true), Some(true), Some(2.0))
        );
        assert_eq!(style_of(&spans, 2).unwrap().color, Some([255, 0, 0, 255]));
        assert_eq!(style_of(&spans, 3), None);
    }

    #[test]
    fn caption_offsets_count_earlier_segments() {
        let f = json!({"captionSegments": [
            {"id": "a", "text": "one two", "startTime": 0, "endTime": 1},
            {"id": "b", "text": "three four five", "startTime": 1, "endTime": 2,
                "wordTimings": [{"word": "three", "start": 1, "end": 1.2}]},
            {"id": "c", "text": "six", "startTime": 2, "endTime": 3}]});
        let f = f.as_object().unwrap();
        assert_eq!(segment_offset(f, 500_000), 0);
        assert_eq!(segment_offset(f, 1_500_000), 2);
        assert_eq!(segment_offset(f, 2_500_000), 3);
    }
}
