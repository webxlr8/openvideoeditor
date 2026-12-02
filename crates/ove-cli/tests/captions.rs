//! Caption tools through the CLI (add-speakers-and-caption-tools tasks 2.1–2.4 and 3.3): captions built with a
//! 2-line limit never draw on more than 2 lines at 9:16 or 16:9 (measured with the renderer's caption layout, at the
//! reference size and at twice it), an impossible character limit warns with the word, short gaps close, subtitle
//! files of many shapes import as one revision, a broken one names its line and changes nothing, SRT export and
//! import round-trip to the millisecond, export without captions is refused, and translation needs an agent and
//! checks the caption ids. The caption texts at both aspects are pinned in `golden/captions-*.txt`
//! (`UPDATE_GOLDEN=1` rewrites them).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]
#![cfg(feature = "media")]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Arc;

use serde_json::{Value, json};

fn ove(lib: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ove"))
        .arg("--library")
        .arg(lib)
        .args(args)
        .env_remove("OVE_LIBRARY")
        .output()
        .unwrap()
}

fn ok(o: &Output) -> Value {
    assert!(o.status.success(), "{}\n{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    serde_json::from_slice(&o.stdout).unwrap()
}

fn err(o: &Output) -> Value {
    assert!(!o.status.success(), "expected a refusal: {}", String::from_utf8_lossy(&o.stdout));
    serde_json::from_slice(&o.stdout).unwrap_or_else(|_| serde_json::from_slice(&o.stderr).unwrap())
}

const TEXT: &str = "Good morning everyone, and welcome to the studio. Today we talk about editing interviews for the web, \
where most people watch without sound. Captions carry the story, so they must be easy to read: short lines, \
steady timing, and no flashing between phrases. Our guest has cut documentaries for twenty years. \
She will show how a careful caption track changes the way an audience follows a conversation, \
especially on a phone held upright. Incomprehensibilities aside, let us begin.";

/// A project "Talk" (aspect `aspect`) with one 60 s audio clip whose media has a transcript of `TEXT`: words of
/// 0.3 s with 0.05 s between them, 0.3 s after commas, 0.8 s after sentences, and 0.3 s before "Our".
fn setup(dir: &Path, aspect: &str) -> PathBuf {
    let lib = dir.join("lib");
    let library = ove_store::Library::open(&lib, Arc::new(ove_core::SystemClock)).unwrap();
    let mut p = library.create("Talk").unwrap();
    let ops: Vec<ove_core::Op> = serde_json::from_value(json!([
        {"op": "setAspectRatio", "aspectRatio": aspect},
        {"op": "addTrack", "track": {"id": "t_a", "name": "Audio", "order": 0, "type": "audio"}},
        {"op": "addMedia", "media": {"id": "m", "data": {"type": "audio", "fileName": "talk.wav", "duration": 60}},
         "entry": {"mediaId": "m", "nativePath": dir.join("talk.wav").display().to_string(), "ownedByBundle": false, "contentId": "cid"}},
        {"op": "addItem", "item": {"id": "a", "trackId": "t_a", "type": "audio", "startTime": 0, "endTime": 60, "mediaItemId": "m"}}
    ]))
    .unwrap();
    p.apply(ops, ove_core::Source::Gui, None).unwrap();
    let bundle = p.bundle().to_path_buf();
    p.close().unwrap();
    let mut t = 0.5f64;
    let mut words = Vec::new();
    for w in TEXT.split_whitespace() {
        words.push(ove_transcribe::Word {
            text: w.into(),
            start_us: (t * 1e6) as i64,
            end_us: ((t + 0.3) * 1e6) as i64,
            confidence: 0.9,
        });
        t += 0.3
            + if w.ends_with('.') {
                0.8
            } else if w.ends_with(',') {
                0.3
            } else {
                0.05
            };
    }
    let tr = ove_transcribe::Transcript { language: "en".into(), model: "base".into(), words, duration_us: 60_000_000 };
    ove_transcribe::cache::store(&bundle, &ove_transcribe::cache::transcript_key("cid", "base", None, false), &tr);
    lib
}

fn doc(lib: &Path) -> ove_core::Document {
    let text = std::fs::read_to_string(lib.join("Talk.ove").join("project.json")).unwrap();
    match ove_core::migrate::open_json(&text).unwrap() {
        ove_core::migrate::Opened::Current(d) => d,
        _ => panic!("not current"),
    }
}

fn history(lib: &Path) -> usize {
    ok(&ove(lib, &["history", "Talk", "--json"]))["revisions"].as_array().unwrap().len()
}

fn captions(d: &ove_core::Document, track: Option<&str>) -> Vec<Arc<ove_core::model::Item>> {
    let mut v: Vec<Arc<ove_core::model::Item>> = d
        .project
        .items
        .values()
        .filter(|i| i.kind == "caption" && track.is_none_or(|t| i.track_id == t))
        .cloned()
        .collect();
    v.sort_by_key(|i| i.start);
    v
}

fn golden(name: &str, got: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(name);
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, got).unwrap();
    }
    let want = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
    assert_eq!(got, want, "{name} differs (UPDATE_GOLDEN=1 rewrites it)");
}

#[test]
fn a_two_line_limit_holds_at_9_16_and_16_9_and_the_texts_are_pinned() {
    for (aspect, file) in [("9:16", "captions-9x16.txt"), ("16:9", "captions-16x9.txt")] {
        let d = tempfile::tempdir().unwrap();
        let lib = setup(d.path(), aspect);
        let n = history(&lib);
        let dry = ok(&ove(
            &lib,
            &["audio", "captions", "Talk", "--lines", "2", "--max-chars", "200", "--preset", "word-pop", "--json"],
        ));
        assert_eq!(dry["dryRun"], true);
        assert_eq!(history(&lib), n, "a dry run changes nothing");
        let r = ok(&ove(
            &lib,
            &[
                "audio",
                "captions",
                "Talk",
                "--lines",
                "2",
                "--max-chars",
                "200",
                "--preset",
                "word-pop",
                "--apply",
                "--json",
            ],
        ));
        assert_eq!(history(&lib), n + 1, "one revision");
        let d = doc(&lib);
        let caps = captions(&d, None);
        assert_eq!(caps.len() as u64, r["count"].as_u64().unwrap());
        let (w, h) = ove_render::eval::reference_size(aspect);
        let mut cache = ove_render::captions::CaptionCache::default();
        let mut text = String::new();
        let mut most = 0;
        for c in &caps {
            let words: Vec<String> =
                c.fields["captionText"].as_str().unwrap().split_whitespace().map(str::to_string).collect();
            for k in [1.0f32, 2.0] {
                let lines =
                    ove_render::captions::line_count(&mut cache, &c.fields, &words, (w as f32 * k, h as f32 * k), k);
                assert!(lines <= 2, "{aspect} at {k}x: {lines} lines for {:?}", c.fields["captionText"]);
                most = most.max(lines);
            }
            text.push_str(&format!(
                "{:.2}\t{:.2}\t{}\n",
                c.start as f64 / 1e6,
                c.end as f64 / 1e6,
                c.fields["captionText"].as_str().unwrap()
            ));
        }
        if aspect == "9:16" {
            assert_eq!(most, 2, "{aspect}: the limit is reached, not just met by short captions");
        }
        golden(file, &text);
    }
}

#[test]
fn an_impossible_limit_warns_and_short_gaps_close() {
    let d = tempfile::tempdir().unwrap();
    let lib = setup(d.path(), "16:9");
    let r = ok(&ove(&lib, &["audio", "captions", "Talk", "--max-chars", "14", "--json"]));
    let warnings = r["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].as_str().unwrap().contains("\"Incomprehensibilities\""));
    let caps = r["captions"].as_array().unwrap();
    assert!(caps.iter().any(|c| c["text"] == "Incomprehensibilities"));
    // 0.3 s gaps (after commas) close at the default 0.5 s; 0.8 s gaps (after sentences) stay.
    ok(&ove(&lib, &["audio", "captions", "Talk", "--words", "4", "--apply", "--json"]));
    let caps = captions(&doc(&lib), None);
    for p in caps.windows(2) {
        let gap = (p[1].start - p[0].end) as f64 / 1e6;
        assert!(
            gap == 0.0 || gap > 0.5,
            "gap {gap} between {:?} and {:?}",
            p[0].fields["captionText"],
            p[1].fields["captionText"]
        );
    }
    assert!(caps.windows(2).any(|p| p[1].start == p[0].end));
    let e = err(&ove(&lib, &["audio", "captions", "Talk", "--gap", "3", "--json"]));
    assert_eq!(e["error"]["code"], "argument.invalid");
}

/// The subtitle corpus: CRLF, UTF-8 with a byte-order mark, Windows-1252, styling tags, hours above 99, WebVTT.
fn corpus(dir: &Path) -> Vec<(PathBuf, usize, &'static str)> {
    let mut out = Vec::new();
    let mut srt = String::new();
    for i in 0..20 {
        srt.push_str(&format!(
            "{}\r\n00:00:{:02},{:03} --> 00:00:{:02},{:03}\r\n<i>Line</i> {i} &amp; more\r\n\r\n",
            i + 1,
            i * 2,
            100,
            i * 2 + 1,
            900
        ));
    }
    let p = dir.join("crlf.srt");
    std::fs::write(&p, &srt).unwrap();
    out.push((p, 20, "Line 0 & more"));
    let p = dir.join("bom.srt");
    std::fs::write(&p, [&[0xEF, 0xBB, 0xBF][..], "1\n00:00:01,000 --> 00:00:02,000\nCafé crème\n".as_bytes()].concat())
        .unwrap();
    out.push((p, 1, "Café crème"));
    let p = dir.join("cp1252.srt");
    std::fs::write(&p, b"1\n00:00:01,000 --> 00:00:02,000\nCaf\xE9 \x93ol\xE9\x94\n").unwrap();
    out.push((p, 1, "Café “olé”"));
    let p = dir.join("hours.srt");
    std::fs::write(&p, "1\n101:00:00,000 --> 101:00:01,500\n<font color=\"red\">{\\an8}Late</font>\n").unwrap();
    out.push((p, 1, "Late"));
    let p = dir.join("web.vtt");
    std::fs::write(&p, "WEBVTT\n\nNOTE x\n\ncue-1\n00:01.000 --> 00:02.000 line:0\n<v Ann>Hi</v> <b>there</b>\n")
        .unwrap();
    out.push((p, 1, "Hi there"));
    out
}

#[test]
fn subtitle_files_import_as_one_revision_and_a_broken_one_changes_nothing() {
    let d = tempfile::tempdir().unwrap();
    let lib = setup(d.path(), "16:9");
    for (file, n, first) in corpus(d.path()) {
        let before = history(&lib);
        let r = ok(&ove(&lib, &["captions", "import", "Talk", file.to_str().unwrap(), "--json"]));
        assert_eq!(r["captions"], n, "{}", file.display());
        assert_eq!(history(&lib), before + 1);
        let caps = captions(&doc(&lib), Some(r["track"].as_str().unwrap()));
        assert_eq!(caps.len(), n);
        assert_eq!(caps[0].fields["captionText"], first, "{}", file.display());
    }
    // The 20-cue file kept its times.
    let caps: Vec<_> = captions(&doc(&lib), None)
        .into_iter()
        .filter(|c| c.fields["captionText"].as_str().unwrap().starts_with("Line"))
        .collect();
    assert_eq!((caps[3].start, caps[3].end), (6_100_000, 7_900_000));
    let hours = captions(&doc(&lib), None).into_iter().find(|c| c.fields["captionText"] == "Late").unwrap();
    assert_eq!(hours.start, 363_600_000_000);

    let broken = d.path().join("broken.srt");
    std::fs::write(&broken, "1\n00:00:01,000 --> 00:00:02,000\nok\n\n2\n00:00:0x,000 --> 00:00:04,000\nno\n").unwrap();
    let before = history(&lib);
    let e = err(&ove(&lib, &["captions", "import", "Talk", broken.to_str().unwrap(), "--json"]));
    assert_eq!(e["error"]["code"], "subtitles.badTime");
    assert_eq!(e["error"]["details"]["line"], 6);
    assert!(e["error"]["message"].as_str().unwrap().contains("line 6"));
    assert_eq!(history(&lib), before);
}

#[test]
fn srt_round_trips_to_the_millisecond_and_export_needs_captions() {
    let d = tempfile::tempdir().unwrap();
    let lib = setup(d.path(), "16:9");
    let out = d.path().join("none.srt");
    let e = err(&ove(&lib, &["captions", "export", "Talk", out.to_str().unwrap(), "--json"]));
    assert_eq!(e["error"]["code"], "captions.none");
    assert!(e["error"]["message"].as_str().unwrap().contains("no captions to export"));

    ok(&ove(&lib, &["audio", "captions", "Talk", "--apply", "--json"]));
    let first = captions(&doc(&lib), None);
    let track = first[0].track_id.clone();
    let srt = d.path().join("talk.srt");
    let r = ok(&ove(&lib, &["captions", "export", "Talk", srt.to_str().unwrap(), "--json"]));
    assert_eq!(r["cues"], first.len());
    let back = ok(&ove(&lib, &["captions", "import", "Talk", srt.to_str().unwrap(), "--json"]));
    let second = captions(&doc(&lib), Some(back["track"].as_str().unwrap()));
    assert_eq!(second.len(), first.len());
    for (a, b) in first.iter().zip(&second) {
        assert_eq!(a.fields["captionText"], b.fields["captionText"]);
        assert_eq!((a.start + 500) / 1000, b.start / 1000);
        assert_eq!((a.end + 500) / 1000, b.end / 1000);
    }
    let vtt = d.path().join("talk.vtt");
    ok(&ove(&lib, &["captions", "export", "Talk", vtt.to_str().unwrap(), "--track", &track, "--words", "--json"]));
    let text = std::fs::read_to_string(&vtt).unwrap();
    assert!(text.starts_with("WEBVTT\n\n00:00:00.500 --> "), "{text}");
    assert!(text.contains(" <00:00:00.850>morning"), "{text}");
}

#[test]
fn translation_needs_an_agent_and_matching_ids() {
    let d = tempfile::tempdir().unwrap();
    let lib = setup(d.path(), "16:9");
    ok(&ove(&lib, &["audio", "captions", "Talk", "--apply", "--json"]));
    let caps = captions(&doc(&lib), None);
    let n = history(&lib);
    // From the command line there is no agent to ask.
    let e = err(&ove(&lib, &["captions", "translate", "Talk", "es", "--json"]));
    assert_eq!(e["error"]["code"], "agent.none");
    assert!(e["error"]["message"].as_str().unwrap().contains("Settings > Agents"));
    // Wrong ids: refused, named, nothing changes.
    let mut wrong: serde_json::Map<String, Value> =
        caps.iter().skip(1).map(|c| (c.id.clone(), json!("hola"))).collect();
    wrong.insert("i_nope".into(), json!("x"));
    let f = d.path().join("wrong.json");
    std::fs::write(&f, Value::Object(wrong).to_string()).unwrap();
    let e = err(&ove(&lib, &["captions", "translate", "Talk", "es", "--from", f.to_str().unwrap(), "--json"]));
    assert_eq!(e["error"]["code"], "captions.translationIds");
    assert!(e["error"]["message"].as_str().unwrap().contains(&caps[0].id));
    assert!(e["error"]["message"].as_str().unwrap().contains("i_nope"));
    assert_eq!(history(&lib), n);
    // Matching ids: one revision, a new track in Spanish with the same timings and spread word timings.
    let good: serde_json::Map<String, Value> =
        caps.iter().map(|c| (c.id.clone(), json!(format!("traducción de {}", c.id)))).collect();
    let f = d.path().join("good.json");
    std::fs::write(&f, Value::Object(good).to_string()).unwrap();
    let r = ok(&ove(&lib, &["captions", "translate", "Talk", "es", "--from", f.to_str().unwrap(), "--json"]));
    assert_eq!(history(&lib), n + 1);
    let d2 = doc(&lib);
    let track = r["track"].as_str().unwrap();
    assert_eq!(d2.track(track).unwrap().fields["language"], "es");
    let es = captions(&d2, Some(track));
    assert_eq!(es.len(), caps.len());
    for (a, b) in caps.iter().zip(&es) {
        assert_eq!((a.start, a.end), (b.start, b.end));
        let timings = b.fields["captionSegments"][0]["wordTimings"].as_array().unwrap();
        assert_eq!(timings.len(), 3);
        assert_eq!(timings[0]["start"], 0);
    }
}

/// MCP requests in order over `ove mcp` (after initialize).
fn mcp(lib: &Path, calls: &[(&str, Value)]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_ove"))
        .arg("--library")
        .arg(lib)
        .arg("mcp")
        .env_remove("OVE_LIBRARY")
        .env("OVE_MCP_HOLD_MS", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let init = ("initialize", json!({"protocolVersion": "2025-06-18", "clientInfo": {"name": "contract"}}));
    let mut replies = Vec::new();
    for (i, (method, params)) in std::iter::once(&init).chain(calls.iter()).enumerate() {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(stdin, "{}", json!({"jsonrpc": "2.0", "id": i + 1, "method": method, "params": params})).unwrap();
        stdin.flush().unwrap();
        let mut reply = String::new();
        out.read_line(&mut reply).unwrap();
        replies.push(serde_json::from_str::<Value>(&reply).unwrap());
    }
    let _ = child.kill();
    let _ = child.wait();
    replies.remove(0);
    replies
}

#[test]
fn the_caption_tools_answer_their_contract_over_mcp() {
    let d = tempfile::tempdir().unwrap();
    let lib = setup(d.path(), "9:16");
    let call = |name: &str, args: Value| ("tools/call", json!({"name": name, "arguments": args}));
    let out = d.path().join("x.vtt");
    let r = mcp(
        &lib,
        &[
            ("tools/list", json!({})),
            call("export_subtitles", json!({"project": "Talk", "out": out})),
            call(
                "caption_from_transcript",
                json!({"project": "Talk", "maxLines": 2, "wordsPerCaption": 6, "case": "upper", "apply": true}),
            ),
            call("translate_captions", json!({"project": "Talk", "language": "es"})),
            call("export_subtitles", json!({"project": "Talk", "out": out, "wordTimestamps": true})),
        ],
    );
    let tools = r[0]["result"]["tools"].as_array().unwrap();
    for name in ["caption_from_transcript", "import_subtitles", "export_subtitles", "translate_captions"] {
        assert!(tools.iter().any(|t| t["name"] == name), "{name} is listed");
    }
    let props = &tools.iter().find(|t| t["name"] == "caption_from_transcript").unwrap()["inputSchema"]["properties"];
    for k in ["wordsPerCaption", "preset", "language", "trackName", "apply", "maxChars", "maxLines", "maxGap", "case"] {
        assert!(props.get(k).is_some(), "caption_from_transcript takes {k}");
    }
    assert_eq!(r[1]["result"]["structuredContent"]["error"]["code"], "captions.none");
    let built = &r[2]["result"]["structuredContent"];
    assert_eq!(r[2]["result"]["isError"], false, "{built}");
    assert!(built["captions"].as_array().unwrap().iter().all(|c| c["words"].as_u64().unwrap() <= 6));
    assert_eq!(built["captions"][0]["text"], "GOOD MORNING EVERYONE,");
    // An agent asking to translate gets the captions to translate; nothing changes.
    let ask = &r[3]["result"]["structuredContent"];
    assert_eq!(ask["status"], "needsTranslation");
    assert_eq!(ask["captions"].as_array().unwrap().len(), built["count"].as_u64().unwrap() as usize);
    assert_eq!(r[4]["result"]["isError"], false);
    assert!(std::fs::read_to_string(&out).unwrap().starts_with("WEBVTT"));
}
