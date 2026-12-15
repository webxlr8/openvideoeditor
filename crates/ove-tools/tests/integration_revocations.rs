//! Revocations apply entry by entry (security review L3 of task 5.2): an entry the app cannot fully read still
//! revokes its id, and an entry without a usable id is skipped without dropping the others.
#![allow(clippy::unwrap_used, reason = "test code: a failure here is a failed test")]

use ove_tools::integrations::{Revoked, parse_index};
use serde_json::json;

#[test]
fn one_odd_revocation_does_not_drop_the_list() {
    let index = json!({"format": 1, "integrations": [], "revoked": [
        {"id": "bad-one", "reason": "Sent files away."},
        {"id": "no-reason"},
        {"id": "odd-reason", "reason": 42},
        {"reason": "no id"},
        {"id": "Not An Id", "reason": "x"},
        "just text",
    ]});
    let r = parse_index("https://reg.example/index/v1.json", &serde_json::to_vec(&index).unwrap()).unwrap();
    assert_eq!(
        r.revoked,
        vec![
            Revoked { id: "bad-one".into(), reason: "Sent files away.".into() },
            Revoked { id: "no-reason".into(), reason: "no reason was given".into() },
            Revoked { id: "odd-reason".into(), reason: "no reason was given".into() },
        ]
    );
}
