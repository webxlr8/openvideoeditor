//! Project packages (improve-interchange-and-packaging tasks 4.1–4.3).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ove_core::ops::Op;
use ove_core::revision::Source;
use ove_store::media::{MediaState, media_status};
use ove_store::package::{PackageError, PackageOptions, TrimRequest, Trimmed, package};
use ove_store::{Mode, Project};
use serde_json::{Value, json};

fn clock() -> Arc<dyn ove_core::Clock> {
    Arc::new(ove_core::SystemClock)
}

/// Deterministic content of `len` bytes.
fn content(len: usize, seed: u8) -> Vec<u8> {
    (0..len).map(|i| ((i as u64).wrapping_mul(2_654_435_761) >> 13) as u8 ^ seed).collect()
}

struct Fixture {
    dir: tempfile::TempDir,
    bundle: PathBuf,
}

impl Fixture {
    fn path(&self, rel: &str) -> PathBuf {
        self.dir.path().join(rel)
    }
}

/// A project with media in three external folders (one file twice, through two paths), one offline file and a
/// title in a named font.
fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    for (rel, len, seed) in [("shoot/a.mov", 300_000, 1), ("sound/b.wav", 200_000, 2), ("gfx/logo.png", 50_000, 3)] {
        let p = dir.path().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, content(len, seed)).unwrap();
    }
    // The same footage again, copied to another folder under another name.
    std::fs::create_dir_all(dir.path().join("backup")).unwrap();
    std::fs::copy(dir.path().join("shoot/a.mov"), dir.path().join("backup/a-copy.mov")).unwrap();
    let library = ove_store::Library::open(dir.path().join("lib"), clock()).unwrap();
    let mut p = library.create("Doc").unwrap();
    let path = |rel: &str| dir.path().join(rel).display().to_string();
    let media = |id: &str, kind: &str, rel: &str, dur: f64| {
        json!({"op": "addMedia", "media": {"id": id, "data": {"type": kind, "fileName": Path::new(rel).file_name().unwrap().to_string_lossy(), "duration": dur}},
               "entry": {"mediaId": id, "nativePath": path(rel), "ownedByBundle": false}})
    };
    let ops: Vec<Op> = serde_json::from_value(json!([
        {"op": "addTrack", "track": {"id": "v", "name": "Main", "order": 0, "type": "video"}},
        {"op": "addTrack", "track": {"id": "a", "name": "Sound", "order": 1, "type": "audio"}},
        media("m1", "video", "shoot/a.mov", 7200.0),
        media("m2", "audio", "sound/b.wav", 60.0),
        media("m3", "image", "gfx/logo.png", 0.0),
        media("m4", "video", "backup/a-copy.mov", 7200.0),
        media("m5", "video", "gone/missing.mov", 10.0),
        {"op": "addItem", "item": {"id": "i1", "trackId": "v", "type": "video", "startTime": 0, "endTime": 20, "name": "One", "mediaItemId": "m1", "trimStart": 600}},
        {"op": "addItem", "item": {"id": "i2", "trackId": "v", "type": "video", "startTime": 20, "endTime": 30, "name": "Two", "mediaItemId": "m1", "trimStart": 3600}},
        {"op": "addItem", "item": {"id": "i3", "trackId": "v", "type": "video", "startTime": 30, "endTime": 32, "name": "Three", "mediaItemId": "m4"}},
        {"op": "addItem", "item": {"id": "i4", "trackId": "a", "type": "audio", "startTime": 0, "endTime": 10, "name": "Music", "mediaItemId": "m2", "trimStart": 5}},
        {"op": "addItem", "item": {"id": "i5", "trackId": "v", "type": "text", "startTime": 32, "endTime": 34, "name": "Card", "textContent": "Hi", "fontFamily": "Inter"}},
        {"op": "addItem", "item": {"id": "i6", "trackId": "v", "type": "video", "startTime": 34, "endTime": 35, "name": "Lost", "mediaItemId": "m5"}}
    ]))
    .unwrap();
    p.apply(ops, Source::Gui, None).unwrap();
    let bundle = p.bundle().to_path_buf();
    p.close().unwrap();
    Fixture { dir, bundle }
}

fn opts(dest: PathBuf) -> PackageOptions {
    PackageOptions { free_space: Some(u64::MAX), ..PackageOptions::new(dest) }
}

fn run(f: &Fixture, o: &PackageOptions) -> Result<ove_store::package::PackageReport, PackageError> {
    package(&f.bundle, o, &AtomicBool::new(false), &mut |_| {}, None, Source::Cli)
}

fn state(bundle: &Path) -> (i64, Vec<(String, String)>) {
    let p = Project::open(bundle, Mode::ReadOnly, clock()).unwrap();
    (p.rev(), p.doc().registry.values().map(|e| (e.media_id.clone(), e.native_path.clone())).collect())
}

#[test]
fn a_package_opens_elsewhere_and_leaves_the_source_unchanged() {
    let f = fixture();
    let before = state(&f.bundle);
    let dest = f.path("out/Doc package");
    let r = run(&f, &opts(dest.clone())).unwrap();
    assert_eq!(state(&f.bundle), before, "source media paths and revision count are unchanged");
    // Three distinct files collected; the copy of a.mov shares the packaged file; one file is offline.
    assert_eq!(r.files_collected, 3, "{r:#?}");
    assert_eq!(r.deduplicated.len(), 1);
    assert_eq!(r.deduplicated[0].media_id, "m4");
    assert_eq!(r.missing.iter().map(|m| m.media_id.as_str()).collect::<Vec<_>>(), vec!["m5"]);
    assert_eq!(r.fonts_not_included, vec!["Inter".to_string()]);
    assert!(r.bytes_copied >= 550_000, "{}", r.bytes_copied);
    assert!(dest.join("package-report.json").is_file());
    assert!(!f.path("out/Doc package.partial").exists());
    let names: Vec<String> = std::fs::read_dir(dest.join("media"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into())
        .collect();
    assert_eq!(names.len(), 3, "{names:?}");

    // Move the package away and hide the original folders: everything that was online is still online.
    let moved = f.path("elsewhere/Doc package");
    std::fs::create_dir_all(moved.parent().unwrap()).unwrap();
    std::fs::rename(&dest, &moved).unwrap();
    for d in ["shoot", "sound", "gfx", "backup"] {
        std::fs::rename(f.path(d), f.path(&format!("{d}-hidden"))).unwrap();
    }
    let p = Project::open(&moved, Mode::ReadOnly, clock()).unwrap();
    let status = media_status(&moved, p.doc());
    for s in &status {
        let want = if s.media_id == "m5" { MediaState::Offline } else { MediaState::Online };
        assert_eq!(s.state, want, "{s:?}");
    }
    let doc = p.doc();
    assert_eq!(doc.registry["m1"].native_path, doc.registry["m4"].native_path, "one copy for both entries");
    assert!(doc.registry["m1"].owned_by_bundle);
    assert_eq!(
        doc.registry["m5"].native_path,
        f.path("gone/missing.mov").display().to_string(),
        "offline stays referenced"
    );
    // The history came along: the relink is one more revision on top of the source's.
    let source_history = Project::open(&f.bundle, Mode::ReadOnly, clock()).unwrap().history().unwrap().len();
    assert_eq!(p.history().unwrap().len(), source_history + 1);
    assert!(p.rev() > before.0);
    // The items are untouched.
    assert_eq!(doc.project.items.len(), 6);
}

#[test]
fn files_that_differ_outside_the_samples_are_both_copied() {
    let f = fixture();
    // Two 5 MiB files of one size that differ only between the sampled regions.
    let big = content(5 << 20, 9);
    let mut other = big.clone();
    other[(1 << 20) + 17] ^= 0xff;
    std::fs::write(f.path("shoot/x.mov"), &big).unwrap();
    std::fs::write(f.path("sound/x.mov"), &other).unwrap();
    assert_eq!(
        ove_store::media::content_id(&f.path("shoot/x.mov")).unwrap(),
        ove_store::media::content_id(&f.path("sound/x.mov")).unwrap(),
        "the sampled ids collide"
    );
    let mut p = Project::open(&f.bundle, Mode::Write, clock()).unwrap();
    let ops: Vec<Op> = serde_json::from_value(json!([
        {"op": "addMedia", "media": {"id": "x1", "data": {"type": "video", "fileName": "x.mov"}},
         "entry": {"mediaId": "x1", "nativePath": f.path("shoot/x.mov").display().to_string(), "ownedByBundle": false}},
        {"op": "addMedia", "media": {"id": "x2", "data": {"type": "video", "fileName": "x.mov"}},
         "entry": {"mediaId": "x2", "nativePath": f.path("sound/x.mov").display().to_string(), "ownedByBundle": false}}
    ]))
    .unwrap();
    p.apply(ops, Source::Gui, None).unwrap();
    p.close().unwrap();
    let r = run(&f, &opts(f.path("out/P"))).unwrap();
    assert_eq!(r.files_collected, 5, "{r:#?}");
    let to = |id: &str| r.collected.iter().find(|c| c.media_id == id).unwrap().to.clone();
    assert_ne!(to("x1"), to("x2"));
    assert_eq!(to("x2"), "media/x-2.mov", "unique names");
}

#[test]
fn cancelling_half_way_leaves_nothing() {
    let f = fixture();
    let dest = f.path("out/P");
    let cancel = AtomicBool::new(false);
    let e = package(
        &f.bundle,
        &opts(dest.clone()),
        &cancel,
        &mut |p| {
            if p >= 0.5 {
                cancel.store(true, Ordering::Relaxed);
            }
        },
        None,
        Source::Cli,
    )
    .unwrap_err();
    assert_eq!(e.code(), "package.cancelled");
    assert!(!dest.exists());
    assert!(!f.path("out/P.partial").exists());
}

#[test]
fn refusals_leave_nothing_and_change_nothing() {
    let f = fixture();
    let dest = f.path("out/P");
    // Not enough space: the message states the estimate and the free bytes.
    let e = run(&f, &PackageOptions { free_space: Some(10_000), ..PackageOptions::new(dest.clone()) }).unwrap_err();
    assert_eq!(e.code(), "package.space");
    let msg = e.to_string();
    assert!(msg.contains("needs about") && msg.contains("10.0 KB is free"), "{msg}");
    assert!(!dest.exists() && !f.path("out/P.partial").exists());
    // Strict with an offline file: names it.
    let e = run(&f, &PackageOptions { strict: true, ..opts(dest.clone()) }).unwrap_err();
    assert_eq!(e.code(), "package.missingMedia");
    assert!(e.to_string().contains("missing.mov"), "{e}");
    assert!(!dest.exists() && !f.path("out/P.partial").exists());
    // A destination that exists is refused and left as it was.
    std::fs::create_dir_all(&dest).unwrap();
    std::fs::write(dest.join("keep.txt"), "mine").unwrap();
    let e = run(&f, &opts(dest.clone())).unwrap_err();
    assert_eq!(e.code(), "package.destinationExists");
    assert_eq!(std::fs::read_to_string(dest.join("keep.txt")).unwrap(), "mine");
    assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 1);
}

#[test]
fn a_stale_partial_is_replaced() {
    let f = fixture();
    let dest = f.path("out/P");
    std::fs::create_dir_all(f.path("out/P.partial/media")).unwrap();
    std::fs::write(f.path("out/P.partial/media/junk.bin"), "old attempt").unwrap();
    run(&f, &opts(dest.clone())).unwrap();
    assert!(!dest.join("media/junk.bin").exists());
    assert!(!f.path("out/P.partial").exists());
}

#[test]
fn zip_and_proxies() {
    let f = fixture();
    std::fs::write(f.bundle.join("proxies/m1.mp4"), "proxy").unwrap();
    let dest = f.path("out/P");
    let r = run(&f, &PackageOptions { zip: true, include_proxies: true, ..opts(dest.clone()) }).unwrap();
    assert_eq!(r.package, f.path("out/P.zip"));
    assert!(r.proxies_included);
    assert!(!dest.exists() && !f.path("out/P.partial").exists());
    let z = zip::ZipArchive::new(std::fs::File::open(f.path("out/P.zip")).unwrap()).unwrap();
    let names: Vec<String> = z.file_names().map(|n| n.unwrap().into_owned()).collect();
    for want in ["P/project.json", "P/package-report.json", "P/proxies/m1.mp4", "P/media/a.mov"] {
        assert!(names.iter().any(|n| n == want), "{want}: {names:?}");
    }
    // Without the option, proxies stay behind.
    run(&f, &opts(f.path("out/Q"))).unwrap();
    assert!(!f.path("out/Q/proxies/m1.mp4").exists());
}

#[test]
fn trimming_keeps_only_the_used_ranges_and_moves_in_points() {
    let f = fixture();
    let dest = f.path("out/T");
    let mut asked: Vec<TrimRequest> = Vec::new();
    // A stand-in for the export pipeline: writes a small file and reports the range it covers.
    let mut trimmer = |r: &TrimRequest, _: &AtomicBool| -> Result<Trimmed, String> {
        std::fs::write(&r.out, format!("{} {}..{}", r.media_id, r.start, r.end)).map_err(|e| e.to_string())?;
        asked.push(r.clone());
        Ok(Trimmed { path: r.out.clone(), start: r.start, duration: r.end - r.start })
    };
    let r = package(
        &f.bundle,
        &PackageOptions { trim_to_used: true, handles: 2.0, ..opts(dest.clone()) },
        &AtomicBool::new(false),
        &mut |_| {},
        Some(&mut trimmer),
        Source::Cli,
    )
    .unwrap();
    // a.mov: two far-apart uses → two ranges; its copy and the music → one each; the logo is copied whole.
    let ranges: Vec<(&str, i64, i64)> = asked.iter().map(|r| (r.media_id.as_str(), r.start, r.end)).collect();
    assert_eq!(
        ranges,
        vec![
            ("m1", 598_000_000, 622_000_000),
            ("m1", 3_598_000_000, 3_612_000_000),
            ("m2", 3_000_000, 17_000_000),
            ("m4", 0, 4_000_000),
        ]
    );
    // Every packaged range is at most the used time plus 2 × 2 s of handles.
    for t in &r.trimmed {
        assert!(t.duration <= 34.0, "{t:?}");
    }
    assert_eq!(r.collected.iter().map(|c| c.media_id.as_str()).collect::<Vec<_>>(), vec!["m3"]);
    let p = Project::open(&dest, Mode::ReadOnly, clock()).unwrap();
    let doc = p.doc();
    let item = |id: &str| doc.item(id).unwrap();
    // The frame at each item's start is the same source frame: in-point minus the range start.
    assert_eq!(item("i1").time_field("trimStart"), 2_000_000);
    assert_eq!(item("i1").media_id(), Some("m1"));
    assert_eq!(item("i2").time_field("trimStart"), 2_000_000);
    assert_eq!(item("i2").media_id(), Some("m1_p2"));
    assert_eq!(item("i4").time_field("trimStart"), 2_000_000);
    let dur = |m: &str| doc.project.media[m].data().unwrap()["duration"].as_f64().unwrap();
    assert_eq!((dur("m1"), dur("m1_p2")), (24.0, 14.0));
    assert!(doc.registry["m1_p2"].owned_by_bundle);
    for s in media_status(&dest, doc) {
        assert!(s.media_id == "m5" || s.state == MediaState::Online, "{s:?}");
    }
    // The report file says the same.
    let v: Value = serde_json::from_str(&std::fs::read_to_string(dest.join("package-report.json")).unwrap()).unwrap();
    assert_eq!(v["trimmed"].as_array().unwrap().len(), 4);
    assert_eq!(v["missing"][0]["mediaId"], "m5");
}

/// Packaging speed for design.md Results: three 300 MB files in external folders. Run with
/// `cargo test -p ove-store --test package -- --ignored --nocapture packaging_speed`.
#[test]
#[ignore = "writes 1.8 GB; a measurement, not a check"]
fn packaging_speed() {
    let f = fixture();
    let mut p = Project::open(&f.bundle, Mode::Write, clock()).unwrap();
    let mut ops = Vec::new();
    for n in 0..3u8 {
        let path = f.path(&format!("big{n}/take{n}.mov"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let chunk = content(1 << 20, n);
        let mut file = std::fs::File::create(&path).unwrap();
        for _ in 0..300 {
            std::io::Write::write_all(&mut file, &chunk).unwrap();
        }
        ops.push(json!({"op": "addMedia", "media": {"id": format!("b{n}"), "data": {"type": "video", "fileName": format!("take{n}.mov")}},
            "entry": {"mediaId": format!("b{n}"), "nativePath": path.display().to_string(), "ownedByBundle": false}}));
    }
    p.apply(serde_json::from_value(Value::Array(ops)).unwrap(), Source::Gui, None).unwrap();
    p.close().unwrap();
    let r = run(&f, &opts(f.path("out/Speed"))).unwrap();
    println!(
        "packaged {} files, {:.1} MB in {:.2} s: {:.1} MB/s",
        r.files_collected,
        r.bytes_copied as f64 / 1e6,
        r.seconds,
        r.mb_per_second
    );
}
