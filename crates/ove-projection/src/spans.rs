//! Per-word styles (`textSpans`, add-viewer-interaction-and-text-fills design D8) and text edits: a span is a range
//! of word indexes, so shortening the text can leave a span past the last word. Apply drops such spans, and check
//! reports each drop as a warning naming the item.

use std::sync::Arc;

use serde_json::Value;

use ove_core::model::{Document, Item};

/// The words a span's indexes count: the text of a text item or the caption text of a caption item, split on
/// whitespace (line breaks are not words).
pub fn word_count(item: &Item) -> usize {
    let key = match item.kind.as_str() {
        "text" => "textContent",
        "caption" => "captionText",
        _ => return 0,
    };
    item.fields.get(key).and_then(Value::as_str).map_or(0, |t| t.split_whitespace().count())
}

/// A span's word range, when it has one.
fn range(span: &Value) -> Option<(u64, u64)> {
    let from = span.get("from")?.as_u64()?;
    let to = span.get("to").and_then(Value::as_u64).unwrap_or(from);
    Some((from, to))
}

/// A span is kept when it starts on a word and does not end before it starts.
fn fits(span: &Value, words: usize) -> bool {
    range(span).is_some_and(|(from, to)| from <= to && (to as usize) < words)
}

/// What was dropped from one item.
#[derive(Debug, Clone, PartialEq)]
pub struct Dropped {
    pub item_id: String,
    /// The dropped spans' word ranges (`from`, `to`).
    pub ranges: Vec<(u64, u64)>,
    /// How many words the item has now.
    pub words: usize,
}

impl Dropped {
    pub fn message(&self) -> String {
        let ranges: Vec<String> = self
            .ranges
            .iter()
            .map(|(a, b)| if a == b { format!("word {a}") } else { format!("words {a} to {b}") })
            .collect();
        format!(
            "item {} has {} word{}: its text span{} for {} {} dropped",
            self.item_id,
            self.words,
            if self.words == 1 { "" } else { "s" },
            if self.ranges.len() == 1 { "" } else { "s" },
            ranges.join(", "),
            if self.ranges.len() == 1 { "is" } else { "are" },
        )
    }
}

/// Drops, in `doc`, the spans of text and caption items that `changed` says were edited and that no longer fit their
/// item's words. `changed(id)` limits the work to items the apply touched.
pub fn drop_out_of_range(doc: &mut Document, changed: &dyn Fn(&str) -> bool) -> Vec<Dropped> {
    let mut out = Vec::new();
    let ids: Vec<String> = doc
        .project
        .items
        .values()
        .filter(|i| matches!(i.kind.as_str(), "text" | "caption") && i.fields.contains_key("textSpans"))
        .map(|i| i.id.clone())
        .filter(|id| changed(id))
        .collect();
    for id in ids {
        let Some(item) = doc.project.items.get(&id) else { continue };
        let Some(spans) = item.fields.get("textSpans").and_then(Value::as_array) else { continue };
        let words = word_count(item);
        let (keep, drop): (Vec<&Value>, Vec<&Value>) = spans.iter().partition(|s| fits(s, words));
        if drop.is_empty() {
            continue;
        }
        let ranges = drop.iter().filter_map(|s| range(s)).collect();
        let mut next = Item::clone(item);
        if keep.is_empty() {
            next.fields.remove("textSpans");
        } else {
            next.fields.insert("textSpans".into(), Value::Array(keep.into_iter().cloned().collect()));
        }
        doc.project.items.insert(id.clone(), Arc::new(next));
        out.push(Dropped { item_id: id, ranges, words });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ove_core::ops::{Op, apply_batch};
    use serde_json::json;

    fn doc() -> Document {
        let ops = vec![
            Op::AddTrack { track: json!({"id": "t", "name": "Text", "order": 0, "type": "video"}) },
            Op::AddItem {
                item: json!({"id": "a", "trackId": "t", "type": "text", "startTime": 0, "endTime": 2,
                    "textContent": "one two three", "textSpans": [{"from": 0, "to": 0, "color": "#ff0"},
                    {"from": 1, "to": 2, "color": "#f00"}, {"from": 4, "to": 5, "color": "#00f"}]}),
            },
        ];
        apply_batch(&Document::new("p", "p", 1), &ops).unwrap().doc
    }

    #[test]
    fn spans_past_the_last_word_are_dropped() {
        let mut d = doc();
        let dropped = drop_out_of_range(&mut d, &|_| true);
        assert_eq!(dropped, vec![Dropped { item_id: "a".into(), ranges: vec![(4, 5)], words: 3 }]);
        assert_eq!(dropped[0].message(), "item a has 3 words: its text span for words 4 to 5 is dropped");
        let spans = d.item("a").unwrap().fields["textSpans"].as_array().unwrap().clone();
        assert_eq!(spans.len(), 2);
        // Untouched items are left as they are.
        let mut d = doc();
        assert!(drop_out_of_range(&mut d, &|_| false).is_empty());
    }
}
