//! The speaker model's manifest through the store (add-speakers-and-caption-tools task 1.1, gate condition): the
//! 29.6 MB download needs the person's consent even though it is below the 50 MB line, the prompt names its size, host
//! and licence, an agent or a feature never starts it, and the person's install goes through the shared downloader and
//! checks the SHA-256.
//!
//! The real file is 29.6 MB, so the install test serves a small stand-in under the same id, version and file name;
//! the consent check uses the real pin.

mod common;

use std::sync::atomic::AtomicBool;

use common::{Mode, Server, body, sha};
use ove_models::manifest::{SPEAKER_FILE, SPEAKER_ID, speaker_manifest};
use ove_models::{Ensure, Origin, Store, UrlOverride, needs_consent};

#[test]
fn the_real_pin_always_needs_consent_and_names_size_host_and_licence() {
    let m = speaker_manifest();
    m.validate().unwrap();
    assert!(m.total_bytes() < ove_models::CONSENT_ABOVE_BYTES, "below the size line, yet it asks");
    assert!(needs_consent(&m));
    let size = ove_models::error::size_text(m.download_bytes());
    assert_eq!(size, "29.6 MB");
    let dir = tempfile::tempdir().unwrap();
    let server = Server::start();
    let s = Store::with_catalog(dir.path(), vec![m]).with_url_override(Some(UrlOverride::Mirror(server.base.clone())));
    for origin in [Origin::Agent, Origin::Feature] {
        match s.ensure_installed(SPEAKER_ID, origin, &mut |_| {}, &AtomicBool::new(false)).unwrap() {
            Ensure::NeedsConsent(n) => {
                assert!(n.message.contains("29.6 MB download from github.com"), "{}", n.message);
                assert!(n.message.contains("licence Apache-2.0"), "{}", n.message);
                assert_eq!(n.bytes, 29_596_979);
            }
            other => panic!("expected NeedsConsent, got {other:?}"),
        }
    }
    assert!(server.requests().is_empty(), "nothing was downloaded");
}

#[test]
fn the_person_installs_through_the_shared_downloader_and_a_damaged_file_is_refused() {
    let good = body(200_000, 31);
    let mut m = speaker_manifest();
    m.files[0].sha256 = sha(&good);
    m.files[0].bytes = good.len() as u64;
    let path = format!("/{SPEAKER_ID}/{}/{SPEAKER_FILE}", m.version);

    let server = Server::start();
    server.add(&path, good.clone(), Mode::Corrupt);
    let dir = tempfile::tempdir().unwrap();
    let s = Store::with_catalog(dir.path(), vec![m.clone()])
        .with_url_override(Some(UrlOverride::Mirror(server.base.clone())));
    assert!(s.ensure_installed(SPEAKER_ID, Origin::Person, &mut |_| {}, &AtomicBool::new(false)).is_err());
    assert!(!s.is_installed(SPEAKER_ID));

    let server = Server::start();
    server.add(&path, good.clone(), Mode::Normal);
    let dir = tempfile::tempdir().unwrap();
    let s = Store::with_catalog(dir.path(), vec![m]).with_url_override(Some(UrlOverride::Mirror(server.base.clone())));
    let got = s.ensure_installed(SPEAKER_ID, Origin::Person, &mut |_| {}, &AtomicBool::new(false)).unwrap();
    let Ensure::Ready(paths) = got else { panic!("not installed: {got:?}") };
    assert_eq!(std::fs::read(&paths[0]).unwrap(), good);
    assert!(paths[0].ends_with(SPEAKER_FILE));
}
