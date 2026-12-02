//! Lottie items whose animation uses features the renderer does not draw (add-viewer-interaction-and-text-fills task
//! 5.3). Import records them in the media's `data.unsupported`; check and verify name the item and the features. The
//! rest of the animation still plays.

use serde_json::Value;

use ove_core::model::Document;

/// `(item id, message)` for every Lottie item whose media lists unsupported features, in item id order.
pub fn unsupported(doc: &Document) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for item in doc.project.items.values().filter(|i| i.kind == "lottie") {
        let Some(media) = item.media_id().and_then(|m| doc.project.media.get(m)) else { continue };
        let features: Vec<&str> = media
            .data()
            .and_then(|d| d.get("unsupported"))
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        if features.is_empty() {
            continue;
        }
        out.push((
            item.id.clone(),
            format!(
                "Lottie item {} uses {} that this app does not draw; the rest of the animation plays",
                item.id,
                features.join(", ")
            ),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ove_core::ops::{Op, apply_batch};
    use serde_json::json;

    #[test]
    fn names_the_item_and_the_features() {
        let ops = vec![
            Op::AddTrack { track: json!({"id": "t", "name": "T", "order": 0, "type": "video"}) },
            Op::AddMedia {
                media: json!({"id": "m", "data": {"type": "lottie", "unsupported": ["expressions", "3D layers"]}}),
                entry: None,
            },
            Op::AddMedia { media: json!({"id": "ok", "data": {"type": "lottie"}}), entry: None },
            Op::AddItem {
                item: json!({"id": "L", "trackId": "t", "type": "lottie", "startTime": 0, "endTime": 2, "mediaItemId": "m"}),
            },
            Op::AddItem {
                item: json!({"id": "K", "trackId": "t", "type": "lottie", "startTime": 2, "endTime": 3, "mediaItemId": "ok"}),
            },
        ];
        let d = apply_batch(&Document::new("p", "p", 1), &ops).unwrap().doc;
        assert_eq!(
            unsupported(&d),
            vec![(
                "L".to_string(),
                "Lottie item L uses expressions, 3D layers that this app does not draw; the rest of the animation plays"
                    .to_string()
            )]
        );
    }
}
