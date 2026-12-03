//! The spend ledger and budgets (task 2.4): a job that fails at the provider shows as failed with its estimate, a
//! project budget is checked against the ledger, and a job waiting for the person's confirmation sends nothing until
//! it is confirmed (or is declined, or expires).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

mod common;

use ove_core::model::Document;
use ove_core::ops::{Op, apply_batch};
use ove_generate::job::Awaiting;
use ove_generate::keys::{KeyStore, MemoryKeyStore};
use ove_generate::spend::ledger;
use ove_generate::{Kind, Provider, Request, Status, execute, new_job, plan};
use serde_json::json;

fn doc() -> Document {
    let ops: Vec<Op> = serde_json::from_value(json!([
        {"op": "addTrack", "track": {"id": "t_overlay", "name": "Overlay", "order": 0, "type": "video"}},
    ]))
    .unwrap();
    apply_batch(&Document::new("p_budget", "P", 1), &ops).unwrap().doc
}

#[test]
fn the_ledger_records_outcomes_and_budgets_hold_jobs_back() {
    // SAFETY: this binary has one test, so nothing reads the environment concurrently.
    unsafe { std::env::set_var("OVE_GENERATE_POLL_MS", "5") };
    let (base, seen) = common::serve(move |m, path, _, _| {
        let host = std::env::var("OVE_FAL_QUEUE_URL").unwrap();
        match (m, path) {
            ("POST", p) if p.starts_with("/fal-ai/") => {
                let v = json!({"request_id": "r1", "status_url": format!("{host}/q/status"), "response_url": format!("{host}/q/result")});
                (200, "application/json", serde_json::to_vec(&v).unwrap())
            }
            ("GET", "/q/status") => (
                200,
                "application/json",
                br#"{"status":"COMPLETED","error":"lip sync failed: no face found"}"#.to_vec(),
            ),
            _ => (404, "application/json", b"{}".to_vec()),
        }
    });
    // SAFETY: as above.
    unsafe { std::env::set_var("OVE_FAL_QUEUE_URL", &base) };
    let dir = tempfile::tempdir().unwrap();
    let bundle = dir.path().join("p.ove");
    let config = dir.path().join("config");
    let keys = MemoryKeyStore::default();
    keys.set(Provider::Fal, "fal-test-key-0123456789").unwrap();
    let d = doc();

    // A paid job that fails at the provider: failed, with its estimate.
    let req =
        Request { prompt: "waves".into(), aspect: Some("16:9".into()), duration: Some(5.0), ..Default::default() };
    let p = plan(&d, Kind::Video, &req, "i_1").unwrap();
    let mut job = new_job(&p, &req, "g_1", 10);
    assert!(execute(&bundle, &mut job, &keys, &|| false).is_err());
    let e = ledger::entries(&bundle);
    assert_eq!(e.len(), 1);
    assert_eq!((e[0].status.as_str(), e[0].estimate_usd), ("failed", Some(0.28)));
    assert_eq!(e[0].by, "you");
    assert!(e[0].error.as_deref().unwrap().contains("no face found"));
    assert_eq!(ledger::spent_usd(&bundle), 0.0, "a failed job does not count");
    assert_eq!(ledger::totals(&e), (0.0, 0.28));

    // A done job counts.
    let mut done = new_job(&p, &req, "g_2", 20);
    done.status = Status::Succeeded;
    ove_generate::job::save(&bundle, &done).unwrap();
    assert_eq!(ledger::spent_usd(&bundle), 0.28);

    // Budgets: none set → within; a project budget of $0.50 → the next $0.28 is over.
    assert!(!ledger::check(&bundle, Some(&config), "p_budget", 0.28, None).over_budget());
    assert_eq!(ledger::set_project_budget(&config, "p_budget", Some(0.5)).unwrap(), Some(0.5));
    assert_eq!(ledger::project_budget(Some(&config), "p_budget"), Some(0.5));
    assert_eq!(ledger::project_budget(Some(&config), "other"), None);
    let c = ledger::check(&bundle, Some(&config), "p_budget", 0.28, None);
    assert!(c.over_budget() && c.over[0].contains("$0.56") && c.over[0].contains("$0.50"), "{c:?}");
    assert!(ledger::check(&bundle, Some(&config), "p_budget", 0.2, None).over.is_empty());
    // An agent session's cap.
    let c = ledger::check(&bundle, Some(&config), "p_budget", 0.1, Some((4.95, 5.0)));
    assert!(c.over.iter().any(|w| w.contains("session")));
    assert!(ledger::set_project_budget(&config, "p_budget", Some(-1.0)).is_err());

    // Over budget: the job waits; executing it sends nothing.
    seen.lock().unwrap().clear();
    let mut waiting = new_job(&p, &req, "g_3", 30);
    waiting.awaiting = Some(Awaiting { reasons: c.over.clone(), quote_id: None });
    ove_generate::job::save(&bundle, &waiting).unwrap();
    let err = execute(&bundle, &mut waiting, &keys, &|| false).unwrap_err();
    assert_eq!(err.code, "spend.needsConfirmation");
    assert!(seen.lock().unwrap().is_empty(), "nothing sent before the person confirms");
    assert_eq!(ledger::entries(&bundle)[0].status, "needsConfirmation");
    assert_eq!(ledger::spent_usd(&bundle), 0.28, "a waiting job does not count");

    // Declined: cancelled, recorded as declined.
    let declined = ove_generate::job::decline(&bundle, "g_3", 40).unwrap();
    assert_eq!(declined.status, Status::Cancelled);
    assert_eq!(ledger::entries(&bundle)[0].status, "declined");
    assert!(ove_generate::job::confirm(&bundle, "g_3", 41).is_err(), "a declined job cannot be confirmed");

    // Confirmed: an ordinary queued job.
    let mut w2 = new_job(&p, &req, "g_4", 50);
    w2.awaiting = Some(Awaiting { reasons: vec!["over".into()], quote_id: Some("q_1".into()) });
    ove_generate::job::save(&bundle, &w2).unwrap();
    let ok = ove_generate::job::confirm(&bundle, "g_4", 60).unwrap();
    assert!(ok.awaiting.is_none() && ok.status == Status::Queued);
    assert_eq!(ledger::spent_usd(&bundle), 0.56, "confirmed, it counts");

    // A wait that is never answered expires after a day, as cancelled.
    let mut w3 = new_job(&p, &req, "g_5", 70);
    w3.awaiting = Some(Awaiting { reasons: vec!["over".into()], quote_id: None });
    ove_generate::job::save(&bundle, &w3).unwrap();
    assert!(ove_generate::job::reap_stale_jobs(&bundle, 70 + 60 * 60_000).failed.iter().all(|j| j.id != "g_5"));
    let r = ove_generate::job::reap_stale_jobs(&bundle, 70 + ove_generate::job::AWAIT_EXPIRES_MS + 1);
    let expired = r.failed.iter().find(|j| j.id == "g_5").unwrap();
    assert_eq!(expired.status, Status::Cancelled);
}
