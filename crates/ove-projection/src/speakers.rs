//! The project speaker list in the projection header (add-speakers-and-caption-tools D3):
//!
//! ```text
//!  * speakers: S1 "Host" #e5484d, S2 "S2" #3e63dd
//! ```
//!
//! The header is informational, except `rev` and this line: editing a speaker's name or colour there and applying
//! renames or recolours that speaker. Ids are fixed: a line naming an id the project does not have is reported as a
//! warning and ignored, and a speaker left out of the line is not removed. Changes merge three ways like item fields:
//! a name equal to the printed revision's name keeps the current one, so a rename made meanwhile in the app stays.

use serde_json::{Value, json};

use ove_core::model::Document;

const PREFIX: &str = "speakers:";

/// One speaker as the header line gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderSpeaker {
    pub id: String,
    pub name: String,
    pub color: Option<String>,
}

fn list(doc: &Document) -> Vec<HeaderSpeaker> {
    doc.project
        .extra
        .get("speakers")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|s| {
                    Some(HeaderSpeaker {
                        id: s.get("id")?.as_str()?.to_string(),
                        name: s.get("name").and_then(Value::as_str).unwrap_or_default().to_string(),
                        color: s.get("color").and_then(Value::as_str).map(str::to_string),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The header line, when the project has speakers.
pub fn header_line(doc: &Document) -> Option<String> {
    let l = list(doc);
    if l.is_empty() {
        return None;
    }
    let parts: Vec<String> = l
        .iter()
        .map(|s| {
            let name = serde_json::to_string(&s.name).unwrap_or_else(|_| "\"\"".into()).replace("*/", "*\\/");
            match &s.color {
                Some(c) => format!("{} {name} {c}", s.id),
                None => format!("{} {name}", s.id),
            }
        })
        .collect();
    Some(format!("{PREFIX} {}", parts.join(", ")))
}

/// Reads a JSON string literal at the start of `s`; returns it and the rest.
fn json_string(s: &str) -> Option<(String, &str)> {
    if !s.starts_with('"') {
        return None;
    }
    let mut escaped = false;
    for (i, c) in s.char_indices().skip(1) {
        match c {
            '\\' if !escaped => escaped = true,
            '"' if !escaped => {
                let lit = &s[..=i];
                return Some((serde_json::from_str(lit).ok()?, &s[i + 1..]));
            }
            _ => escaped = false,
        }
    }
    None
}

/// The speakers of the header's `speakers:` line: `None` without the line, `Some(Err)` when it cannot be read.
pub fn parse_header(text: &str) -> Option<Result<Vec<HeaderSpeaker>, String>> {
    let t = text.trim_start();
    if !t.starts_with("/*") {
        return None;
    }
    let end = t.find("*/")?;
    let line = t[..end].lines().map(|l| l.trim().trim_start_matches('*').trim()).find(|l| l.starts_with(PREFIX))?;
    let mut rest = line[PREFIX.len()..].trim();
    let mut out = Vec::new();
    let bad = |why: &str| Some(Err(format!("the header's speakers line cannot be read: {why}")));
    while !rest.is_empty() {
        let Some((id, after)) = rest.split_once(' ') else { return bad("each speaker is an id and a quoted name") };
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
            return bad(&format!("{id:?} is not a speaker id"));
        }
        let Some((name, after)) = json_string(after.trim_start()) else {
            return bad(&format!("the name of {id} must be in double quotes"));
        };
        let after = after.trim_start();
        let (color, after) = match after.strip_prefix('#') {
            Some(c) => {
                let len = c.find([',', ' ']).unwrap_or(c.len());
                (Some(format!("#{}", &c[..len])), &c[len..])
            }
            None => (None, after),
        };
        out.push(HeaderSpeaker { id: id.to_string(), name, color });
        let after = after.trim_start();
        rest = match after.strip_prefix(',') {
            Some(r) => r.trim_start(),
            None if after.is_empty() => after,
            None => return bad(&format!("expected a comma after {id}")),
        };
    }
    Some(Ok(out))
}

fn is_color(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit())
}

/// What applying the header's speakers changed: speakers renamed or recoloured, and warnings.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outcome {
    pub changed: usize,
    pub warnings: Vec<String>,
}

/// Applies the header speakers to `target` (built from `current`): a name or colour that differs from the printed
/// revision `base` replaces the current one.
pub fn apply(header: &[HeaderSpeaker], base: &Document, current: &Document, target: &mut Document) -> Outcome {
    let mut out = Outcome::default();
    let was = list(base);
    let mut now = list(current);
    for h in header {
        let Some(cur) = now.iter_mut().find(|s| s.id == h.id) else {
            out.warnings.push(format!("the project has no speaker {}; its header entry is ignored", h.id));
            continue;
        };
        let printed = was.iter().find(|s| s.id == h.id);
        let mut touched = false;
        if printed.is_none_or(|p| p.name != h.name) && cur.name != h.name {
            if h.name.trim().is_empty() {
                out.warnings.push(format!("speaker {} needs a name; its rename is ignored", h.id));
            } else {
                cur.name = h.name.trim().to_string();
                touched = true;
            }
        }
        if let Some(c) = &h.color
            && printed.is_none_or(|p| p.color.as_deref() != Some(c))
            && cur.color.as_deref() != Some(c)
        {
            if is_color(c) {
                cur.color = Some(c.to_ascii_lowercase());
                touched = true;
            } else {
                out.warnings.push(format!("speaker {}: {c} is not a #rrggbb colour; it is ignored", h.id));
            }
        }
        out.changed += usize::from(touched);
    }
    if out.changed > 0
        && let Some(Value::Array(arr)) = target.project.extra.get_mut("speakers")
    {
        for s in arr.iter_mut() {
            let Some(id) = s.get("id").and_then(Value::as_str).map(str::to_string) else { continue };
            if let Some(n) = now.iter().find(|n| n.id == id) {
                s["name"] = json!(n.name);
                if let Some(c) = &n.color {
                    s["color"] = json!(c);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ove_core::ops::{Op, apply_batch};

    fn doc(speakers: Value) -> Document {
        let d = Document::new("p", "p", 1);
        let ops =
            vec![Op::UpdateProject { set: [("speakers".to_string(), speakers)].into_iter().collect(), unset: vec![] }];
        apply_batch(&d, &ops).unwrap().doc
    }

    #[test]
    fn the_line_round_trips_with_quotes_and_commas() {
        let d = doc(json!([{"id": "S1", "name": "Ann, \"the host\"", "color": "#e5484d"}, {"id": "S2", "name": "S2"}]));
        let line = header_line(&d).unwrap();
        assert_eq!(line, r##"speakers: S1 "Ann, \"the host\"" #e5484d, S2 "S2""##);
        let text = format!("/*\n * {line}\n * rev: 1\n */\n");
        let got = parse_header(&text).unwrap().unwrap();
        assert_eq!(got, list(&d));
        assert!(header_line(&Document::new("p", "p", 1)).is_none());
        assert!(parse_header("/*\n * rev: 1\n */").is_none());
        assert!(parse_header("/*\n * speakers: S1 Host\n */").unwrap().is_err());
    }

    #[test]
    fn renames_merge_three_ways_and_unknown_ids_warn() {
        let base = doc(json!([{"id": "S1", "name": "S1", "color": "#111111"}, {"id": "S2", "name": "S2"}]));
        // Meanwhile the person renamed S1 in the app.
        let current = doc(json!([{"id": "S1", "name": "Ann", "color": "#111111"}, {"id": "S2", "name": "S2"}]));
        let header = vec![
            HeaderSpeaker { id: "S1".into(), name: "S1".into(), color: Some("#111111".into()) },
            HeaderSpeaker { id: "S2".into(), name: "Host".into(), color: Some("#00FF00".into()) },
            HeaderSpeaker { id: "S9".into(), name: "X".into(), color: None },
        ];
        let mut target = current.clone();
        let o = apply(&header, &base, &current, &mut target);
        assert_eq!(o.changed, 1);
        assert_eq!(o.warnings.len(), 1);
        assert!(o.warnings[0].contains("S9"));
        let l = list(&target);
        assert_eq!(l[0].name, "Ann", "the app's rename stays");
        assert_eq!(l[1].name, "Host");
        assert_eq!(l[1].color.as_deref(), Some("#00ff00"));
    }
}
