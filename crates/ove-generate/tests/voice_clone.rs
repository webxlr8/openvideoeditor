//! Instant voice clones against a local ElevenLabs stand-in: one multipart request with the name and the samples,
//! the key only in `xi-api-key`, the new voice's id back.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

mod common;

use common::serve;
use ove_generate::providers::elevenlabs::{Sample, clone_voice};

const KEY: &str = "el-test-key-0123456789abcdef";

#[test]
fn a_clone_is_one_multipart_request() {
    let (base, seen) = serve(|method, path, _, _| match (method, path) {
        ("POST", "/v1/voices/add") => {
            (200, "application/json", br#"{"voice_id":"Vx12abcdefghijklmnop","requires_verification":false}"#.to_vec())
        }
        _ => (404, "text/plain", b"no".to_vec()),
    });
    // SAFETY: this test binary has one test, so no other thread reads the environment while it is set.
    unsafe { std::env::set_var("OVE_ELEVENLABS_URL", &base) };
    let samples = [Sample { file_name: "talk sample.wav".into(), bytes: b"RIFF-fake-wav".to_vec() }];
    let v = clone_voice(KEY, " Ana's voice ", "from the interview", &samples).unwrap();
    assert_eq!(
        (v.id.as_str(), v.name.as_str(), v.category.as_deref()),
        ("Vx12abcdefghijklmnop", "Ana's voice", Some("cloned"))
    );

    let s = seen.lock().unwrap();
    let (_, _, headers, body) = &s[0];
    assert_eq!(headers.get("xi-api-key").map(String::as_str), Some(KEY));
    assert!(headers.get("content-type").unwrap().starts_with("multipart/form-data; boundary=ove-"));
    assert!(body.contains("name=\"name\"\r\n\r\nAna's voice\r\n"), "{body}");
    assert!(body.contains("name=\"description\"\r\n\r\nfrom the interview\r\n"));
    assert!(
        body.contains(
            "name=\"files\"; filename=\"talksample.wav\"\r\nContent-Type: audio/wav\r\n\r\nRIFF-fake-wav\r\n"
        ),
        "{body}"
    );
    drop(s);
    // A line break in a value cannot start another form part.
    clone_voice(KEY, "Ana\r\nContent-Disposition: form-data; name=\"x\"", "", &samples).unwrap();
    {
        let s = seen.lock().unwrap();
        let body = &s.last().unwrap().3;
        let want = "name=\"name\"\r\n\r\nAna  Content-Disposition: form-data; name=\"x\"\r\n";
        assert!(body.contains(want), "{body:?}");
    }
    assert_eq!(clone_voice(KEY, " ", "", &samples).unwrap_err().code, "argument.invalid");
    assert_eq!(clone_voice(KEY, "x", "", &[]).unwrap_err().code, "argument.invalid");
}
