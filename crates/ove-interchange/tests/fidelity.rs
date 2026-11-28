//! Extended properties in exchange (improve-interchange-and-packaging): the document-to-model conversion of each
//! property, lossless OpenTimelineIO, and the fallback when its extra data is gone.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_interchange::model::build_with;
use ove_interchange::{ClipKind, Format, KeyProp, Rate, export, read, to_ops};
use serde_json::{Map, Value, json};

/// A main clip with every extended property, a hidden clip, an audio clip with level and fades, a title, a caption,
/// a motion-graphics item, an adjustment layer and a placeholder.
pub fn rich() -> Document {
    let ops: Vec<Op> = serde_json::from_value(json!([
        {"op": "addTrack", "track": {"id": "t_cap", "name": "Captions", "order": 0, "type": "caption"}},
        {"op": "addTrack", "track": {"id": "t_fx", "name": "Look", "order": 1, "type": "adjustment"}},
        {"op": "addTrack", "track": {"id": "t_text", "name": "Text", "order": 2, "type": "video", "locked": true}},
        {"op": "addTrack", "track": {"id": "t_main", "name": "Main", "order": 3, "type": "video"}},
        {"op": "addTrack", "track": {"id": "t_audio", "name": "Music", "order": 4, "type": "audio", "muted": false}},
        {"op": "addMedia", "media": {"id": "m1", "data": {"type": "video", "fileName": "a001.mov", "duration": 20, "hasAudio": true,
            "width": 3840, "height": 2160, "thumbnailIds": ["th1"],
            "sourceTimecode": {"frames": 2_160_000, "rateNum": 25, "rateDen": 1, "dropFrame": false, "source": "container"}}},
         "entry": {"mediaId": "m1", "nativePath": "/Volumes/Footage/a001.mov", "ownedByBundle": false}},
        {"op": "addMedia", "media": {"id": "m2", "data": {"type": "audio", "fileName": "score.wav", "duration": 60}},
         "entry": {"mediaId": "m2", "nativePath": "/Volumes/Footage/score.wav", "ownedByBundle": false}},
        {"op": "addItem", "item": {"id": "a", "trackId": "t_main", "type": "video", "startTime": 0, "endTime": 4, "name": "Hero",
            "mediaItemId": "m1", "trimStart": 1.5,
            "transform": {"x": 200, "y": -40, "scale": 1.2, "rotation": 10, "flipX": true},
            "crop": {"top": 5, "right": 10, "bottom": 0, "left": 2.5}, "opacity": 0.8, "volume": 50,
            "audioFadeIn": {"duration": 1}, "audioFadeOut": {"duration": 0.5, "easing": "ease-out"},
            "keyframeTracks": [
                {"property": "scale", "keyframes": [{"time": 0, "value": 1.0}, {"time": 2, "value": 1.5}]},
                {"property": "opacity", "easing": "ease-in", "keyframes": [{"time": 1, "value": 1}, {"time": 3, "value": 0.25}]},
                {"property": "gaussianBlur", "keyframes": [{"time": 0, "value": 0}, {"time": 1, "value": 8}]}
            ],
            "effects": [{"id": "fx1", "type": "blur", "intensity": 0.4}],
            "colorGrading": {"exposure": 0.2, "saturation": -0.1},
            "colorGrade": {"wheels": {"gain": {"r": 0.1, "g": 0.0, "b": -0.05, "y": 0.0}}},
            "zExtra": {"kept": ["unknown", 1]}}},
        {"op": "addItem", "item": {"id": "b", "trackId": "t_main", "type": "video", "startTime": 4, "endTime": 6, "name": "Spare",
            "mediaItemId": "m1", "trimStart": 8, "hidden": true}},
        {"op": "addItem", "item": {"id": "s", "trackId": "t_audio", "type": "audio", "startTime": 0, "endTime": 10, "name": "Score",
            "mediaItemId": "m2", "volume": 25, "audioFadeIn": {"duration": 2},
            "keyframeTracks": [{"property": "volume", "keyframes": [{"time": 0, "value": 25}, {"time": 5, "value": 100}]}]}},
        {"op": "addItem", "item": {"id": "t", "trackId": "t_text", "type": "text", "startTime": 0.5, "endTime": 2.5, "name": "Title",
            "textContent": "Hello", "fontFamily": "Inter", "fontSize": 96, "color": "#ffcc00"}},
        {"op": "addItem", "item": {"id": "c", "trackId": "t_cap", "type": "caption", "startTime": 0, "endTime": 3, "name": "Captions",
            "captionText": "hi there",
            "captionSegments": [{"id": "s1", "text": "hi there", "startTime": 0, "endTime": 3,
                "wordTimings": [{"word": "hi", "start": 0, "end": 1}, {"word": "there", "start": 1, "end": 3}]}]}},
        {"op": "addItem", "item": {"id": "g", "trackId": "t_fx", "type": "adjustment", "startTime": 0, "endTime": 6, "name": "Warm",
            "colorGrading": {"temperature": 0.3}}},
        {"op": "addItem", "item": {"id": "p", "trackId": "t_text", "type": "video", "startTime": 3, "endTime": 5, "name": "B-roll here",
            "pending": true, "pendingDescription": "city at night"}}
    ]))
    .unwrap();
    apply_batch(&Document::new("p", "Rich", 1), &ops).unwrap().doc
}

fn clip<'a>(t: &'a ove_interchange::Timeline, name: &str) -> &'a ove_interchange::Clip {
    t.video.iter().chain(&t.audio).flat_map(|tr| &tr.clips).find(|c| c.name == name).unwrap_or_else(|| panic!("{name}"))
}

#[test]
fn document_to_model_converts_each_property() {
    let d = rich();
    let (t, _) = build_with(&d, None, Rate { num: 25, den: 1 }, false);
    let hero = clip(&t, "Hero");
    let p = &hero.props;
    assert_eq!((p.transform.x, p.transform.y, p.transform.scale, p.transform.rotation), (200.0, -40.0, 1.2, 10.0));
    assert!(p.transform.flip_x);
    assert_eq!((p.crop.top, p.crop.right, p.crop.bottom, p.crop.left), (5.0, 10.0, 0.0, 2.5));
    assert_eq!(p.opacity, 0.8);
    assert!((p.volume_db + 6.0206).abs() < 1e-3, "{}", p.volume_db);
    assert_eq!((p.fade_in, p.fade_out), (25, 13));
    assert_eq!(p.media_size, Some((3840, 2160)));
    let scale = p.keys(KeyProp::Scale).unwrap();
    assert_eq!(scale.keys.iter().map(|k| (k.frame, k.value)).collect::<Vec<_>>(), vec![(0, 1.0), (50, 1.5)]);
    let opacity = p.keys(KeyProp::Opacity).unwrap();
    assert_eq!(opacity.easing, "ease-in");
    assert_eq!(opacity.keys[1].frame, 75);
    // Blur keyframes are not an exchange property.
    assert_eq!(p.keyframes.len(), 2);
    let tc = hero.source_tc.unwrap();
    assert_eq!((tc.frames, tc.rate, tc.label()), (2_160_000, Rate { num: 25, den: 1 }, "24:00:00:00".to_string()));
    assert!(hero.enabled);
    // Hidden items are written as disabled clips, not left out.
    assert!(!clip(&t, "Spare").enabled);
    let score = clip(&t, "Score");
    assert!((score.props.volume_db + 12.0412).abs() < 1e-3);
    assert_eq!(score.props.keys(KeyProp::Volume).unwrap().keys[1].value, 100.0);
    // Defaults.
    let title = clip(&t, "Title");
    assert!(title.props.transform.is_identity() && title.props.crop.is_empty() && title.props.opacity == 1.0);
    assert_eq!(title.props.volume_db, 0.0);
    // Non-exchange items are only kept by the lossless build.
    assert!(t.video.iter().flat_map(|tr| &tr.clips).all(|c| c.kind != ClipKind::Other));
    let (all, _) = build_with(&d, None, Rate { num: 25, den: 1 }, true);
    let kinds: Vec<_> = all.video.iter().flat_map(|tr| &tr.clips).map(|c| c.name.as_str()).collect();
    for n in ["Captions", "Warm", "B-roll here"] {
        assert!(kinds.contains(&n), "{n}: {kinds:?}");
    }
}

/// Item fields without the ids an import replaces.
fn comparable(v: &Value) -> Map<String, Value> {
    let mut o = v.as_object().unwrap().clone();
    for k in ["id", "trackId", "mediaItemId"] {
        o.remove(k);
    }
    o
}

fn import_into_new(text: &str, format: Format) -> (Document, ove_interchange::ImportSummary) {
    let t = read(text, format, Rate::FPS30).unwrap();
    let blank = Document::new("q", "New", 2);
    let (ops, summary) = to_ops(&blank, &t, 1_700_000_000_000);
    (apply_batch(&blank, &ops).unwrap_or_else(|e| panic!("{e:?}")).doc, summary)
}

#[test]
fn otio_round_trip_is_lossless() {
    let d = rich();
    let text = export(&d, None, Format::Otio, Rate::FPS30);
    let (back, summary) = import_into_new(&text, Format::Otio);
    assert!(summary.not_restored.is_empty(), "{:?}", summary.not_restored);
    assert_eq!(summary.missing, Vec::<String>::new());
    assert_eq!(back.project.items.len(), d.project.items.len());
    for orig in d.project.items.values() {
        let got = back
            .project
            .items
            .values()
            .find(|i| i.name() == orig.name())
            .unwrap_or_else(|| panic!("{} missing", orig.name()));
        assert_eq!(comparable(&got.to_json()), comparable(&orig.to_json()), "{}", orig.name());
        // Same track (by its fields), same media file.
        let (a, b) = (d.track(&orig.track_id).unwrap(), back.track(&got.track_id).unwrap());
        assert_eq!((&a.name, &a.kind, a.order, &a.fields), (&b.name, &b.kind, b.order, &b.fields));
        if let Some(m) = orig.media_id() {
            let new_m = got.media_id().unwrap();
            assert_eq!(d.registry[m].native_path, back.registry[new_m].native_path);
            let (od, nd) = (d.project.media[m].data().unwrap(), back.project.media[new_m].data().unwrap());
            assert_eq!(od.get("sourceTimecode"), nd.get("sourceTimecode"));
            assert_eq!(od.get("width"), nd.get("width"));
            assert!(nd.get("thumbnailIds").is_none(), "bundle-local fields are left out");
        }
    }
    // Same-path media is registered once.
    assert_eq!(back.project.media.len(), 2);
}

#[test]
fn otio_without_extra_data_imports_cuts_and_reports() {
    let d = rich();
    let mut v: Value = serde_json::from_str(&export(&d, None, Format::Otio, Rate::FPS30)).unwrap();
    // Another tool drops our metadata.
    fn strip(v: &mut Value) {
        match v {
            Value::Object(o) => {
                if let Some(Value::Object(m)) = o.get_mut("metadata") {
                    m.remove("ove");
                }
                o.values_mut().for_each(strip);
            }
            Value::Array(a) => a.iter_mut().for_each(strip),
            _ => {}
        }
    }
    strip(&mut v);
    let (back, summary) = import_into_new(&v.to_string(), Format::Otio);
    assert_eq!(summary.not_restored.len(), 1, "{:?}", summary.not_restored);
    let note = &summary.not_restored[0];
    for p in ["position", "crop", "opacity", "volume", "keyframes", "effects", "colour grades"] {
        assert!(note.contains(p), "{p}: {note}");
    }
    // Cuts and media survive.
    let hero = back.project.items.values().find(|i| i.name() == "Hero").unwrap();
    assert_eq!((hero.start, hero.end, hero.time_field("trimStart")), (0, 4_000_000, 1_500_000));
    assert_eq!(back.registry[hero.media_id().unwrap()].native_path, "/Volumes/Footage/a001.mov");
    assert!(hero.fields.get("transform").is_none());
    // The OTIO `enabled` flag keeps the hidden clip hidden.
    let spare = back.project.items.values().find(|i| i.name() == "Spare").unwrap();
    assert_eq!(spare.fields.get("hidden"), Some(&json!(true)));
    // The source timecode came back from the media's available range.
    assert_eq!(hero.time_field("trimStart"), 1_500_000);
}

#[test]
fn otio_from_a_newer_version_falls_back_and_says_so() {
    let d = rich();
    let text = export(&d, None, Format::Otio, Rate::FPS30).replace("\"version\": 1", "\"version\": 99");
    let t = read(&text, Format::Otio, Rate::FPS30).unwrap();
    assert!(t.notes.iter().any(|n| n.contains("newer version")), "{:?}", t.notes);
    assert!(t.video.iter().chain(&t.audio).flat_map(|tr| &tr.clips).all(|c| c.ove.is_none()));
}

#[test]
fn an_edl_leaves_out_hidden_clips_and_says_so() {
    let d = rich();
    let out = ove_interchange::export_with_report(&d, None, Format::Edl, Rate::FPS30);
    assert!(!out.text.contains("Spare"), "{}", out.text);
    assert!(out.report.omitted.iter().any(|o| o.kind == "hidden items" && o.count == 1), "{:?}", out.report);
}
