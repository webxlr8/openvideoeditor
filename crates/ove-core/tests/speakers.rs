//! The project speaker list and per-media speaker maps (add-speakers-and-caption-tools task 1.4): both are optional,
//! validated like other known fields, kept through a save and open, undone like any change, and a document without
//! them (any earlier document) opens unchanged.
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "test code: a failure here is a failed test")]

use ove_core::invariants::check_document;
use ove_core::migrate::{Opened, open_json};
use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_core::schema::Severity;
use serde_json::{Value, json};

fn base() -> Document {
    let ops = vec![Op::AddMedia {
        media: json!({"id": "m", "data": {"type": "audio", "fileName": "a.wav", "duration": 10}}),
        entry: Some(json!({"mediaId": "m", "nativePath": "/a.wav", "ownedByBundle": false})),
    }];
    apply_batch(&Document::new("p", "P", 1), &ops).unwrap().doc
}

fn with(speakers: Value, map: Value) -> Result<Document, &'static str> {
    let ops = vec![
        Op::UpdateProject { set: [("speakers".to_string(), speakers)].into_iter().collect(), unset: vec![] },
        Op::UpdateMedia {
            id: "m".into(),
            set: [("speakerMap".to_string(), map)].into_iter().collect(),
            unset: vec![],
            entry_set: Default::default(),
            entry_unset: vec![],
        },
    ];
    apply_batch(&base(), &ops).map(|a| a.doc).map_err(|e| e.code)
}

fn errors(d: &Document) -> Vec<&'static str> {
    check_document(d).into_iter().filter(|i| i.severity == Severity::Error).map(|i| i.code).collect()
}

#[test]
fn speakers_round_trip_through_save_and_open_and_undo() {
    let d = with(
        json!([{"id": "S1", "name": "Host", "color": "#e5484d"}, {"id": "S2", "name": "Guest", "color": "#3e63dd"}]),
        json!({"c0": "S1", "c1a": "S2", "c1b": "S1"}),
    )
    .unwrap();
    assert!(errors(&d).is_empty());
    let text = d.to_string_pretty();
    let Opened::Current(back) = open_json(&text).unwrap() else { panic!("not current") };
    assert_eq!(back.to_json(), d.to_json());
    assert_eq!(back.project.extra["speakers"][0]["name"], "Host");
    assert_eq!(back.project.media["m"].fields["speakerMap"]["c1b"], "S1");

    // The inverse of the change restores the document without speakers.
    let ops = vec![Op::UpdateProject {
        set: [("speakers".to_string(), json!([{"id": "S1", "name": "S1", "color": "#e5484d"}]))].into_iter().collect(),
        unset: vec![],
    }];
    let applied = apply_batch(&d, &ops).unwrap();
    let undone = apply_batch(&applied.doc, &applied.inverse).unwrap().doc;
    assert_eq!(undone.project.extra["speakers"], d.project.extra["speakers"]);
}

#[test]
fn a_document_without_speakers_opens_unchanged() {
    let d = base();
    let text = d.to_string_pretty();
    assert!(!text.contains("speakers") && !text.contains("speakerMap"));
    let Opened::Current(back) = open_json(&text).unwrap() else { panic!("not current") };
    assert_eq!(back.to_string_pretty(), text);
}

#[test]
fn bad_speaker_fields_are_reported() {
    let dup = with(json!([{"id": "S1", "name": "a"}, {"id": "S1", "name": "b"}]), json!({}));
    let codes = match dup {
        Ok(d) => errors(&d),
        Err(c) => vec![c],
    };
    assert!(codes.contains(&"speaker.id.unique"), "{codes:?}");
    let wrong = with(json!([{"id": "S1", "name": 3}]), json!({}));
    let codes = match wrong {
        Ok(d) => errors(&d),
        Err(c) => vec![c],
    };
    assert!(codes.contains(&"value.type"), "{codes:?}");
    let not_object = with(json!([]), json!(["S1"]));
    let codes = match not_object {
        Ok(d) => errors(&d),
        Err(c) => vec![c],
    };
    assert!(codes.contains(&"value.type"), "{codes:?}");
}
