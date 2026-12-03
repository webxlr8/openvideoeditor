//! fal.ai queue API: `POST https://queue.fal.run/<endpoint>` with `Authorization: Key <key>`, then poll the returned
//! `status_url` (IN_QUEUE → IN_PROGRESS → COMPLETED) and read `response_url`. Cancel with `PUT cancel_url`.
//!
//! Those URLs come from fal's reply; the key is attached only when they are on fal's own API domains (see
//! [`key_allowed`]). The output itself is downloaded without the key.

use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use super::{GenError, Output, Result, Run, agent, base, ext_for, fetch, http_error, poll_interval};
use crate::build::{self, Inputs};
use crate::catalog::{Kind, Model};
use crate::job::{RemoteRef, Request};

/// The endpoint and body for a request with a legacy first-frame / reference `image` (sent as a `data:` URI).
pub fn input(model: &Model, req: &Request, aspect: &str) -> Result<(String, Value)> {
    let inputs = Inputs::legacy(model.kind, req)?;
    input_with(model, req, aspect, &inputs)
}

/// The endpoint and body for a request whose inputs are resolved (uploaded) already.
pub fn input_with(model: &Model, req: &Request, aspect: &str, inputs: &Inputs) -> Result<(String, Value)> {
    let c = build::call(model, req, aspect, inputs, &Map::new())?;
    Ok((c.endpoint, c.body))
}

/// The output URL in a result body: at the mode's pointer, else in the usual places (image, video or audio models).
pub fn output_url_at<'v>(v: &'v Value, pointer: Option<&str>) -> Option<&'v str> {
    pointer.filter(|p| p.starts_with('/')).and_then(|p| v.pointer(p)).and_then(Value::as_str).or_else(|| output_url(v))
}

/// The output URL in a result body (image, video or audio models).
pub fn output_url(v: &Value) -> Option<&str> {
    v.pointer("/images/0/url")
        .or_else(|| v.pointer("/video/url"))
        .or_else(|| v.pointer("/image/url"))
        .or_else(|| v.pointer("/audio/url"))
        .or_else(|| v.pointer("/videos/0/url"))
        .and_then(Value::as_str)
}

/// The queue API root.
pub const QUEUE_URL: &str = "https://queue.fal.run";
/// fal's own API domains (the queue is `queue.fal.run`; storage and REST APIs live under `fal.ai`). Only these, over
/// https, or the configured queue root itself, ever receive the key.
pub const API_DOMAINS: &[&str] = &["fal.run", "fal.ai"];
/// Longest a queued request is followed before giving up (`OVE_GENERATE_TIMEOUT_S` overrides it).
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30 * 60);

fn timeout() -> Duration {
    std::env::var("OVE_GENERATE_TIMEOUT_S")
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s > 0.0)
        .map(Duration::from_secs_f64)
        .unwrap_or(DEFAULT_TIMEOUT)
}

/// Whether the key may be sent to `url`: https on one of [`API_DOMAINS`], or the same origin as `root` (the queue
/// root in use, which is the real one unless a development override is in effect). URLs come from fal's replies, so
/// a spoofed or tampered reply must not be able to collect the key.
pub fn key_allowed(url: &str, root: &str) -> bool {
    use ove_guard::endpoint::origin;
    let Some(o) = origin(url) else { return false };
    if o.scheme == "https" && API_DOMAINS.iter().any(|d| o.host_within(d)) {
        return true;
    }
    origin(root).is_some_and(|r| r.same_as(&o))
}

fn refuse_url(what: &str, url: &str) -> GenError {
    let host = ove_guard::endpoint::origin(url).map(|o| o.host).unwrap_or_else(|| "an unusable address".into());
    GenError::new(
        "provider.failed",
        format!("fal.ai: the {what} address points to {host}, not to fal.ai; the key was not sent there"),
    )
}

/// Submits a request to the queue and returns where to follow it. The status and result URLs from the reply must be
/// on fal's own API domains ([`key_allowed`]), or nothing is returned; a cancel URL elsewhere is dropped.
/// `now_ms` is recorded as the submit time the timeout is measured from.
pub fn submit(model: &Model, req: &Request, aspect: &str, key: &str, now_ms: i64) -> Result<RemoteRef> {
    let inputs = Inputs::legacy(model.kind, req)?;
    submit_with(model, req, aspect, &inputs, key, now_ms)
}

/// [`submit`] with inputs already resolved (uploaded references, prepared source clips).
pub fn submit_with(
    model: &Model,
    req: &Request,
    aspect: &str,
    inputs: &Inputs,
    key: &str,
    now_ms: i64,
) -> Result<RemoteRef> {
    let c = build::call(model, req, aspect, inputs, &Map::new())?;
    let (endpoint, body, output) = (c.endpoint, c.body, c.output);
    let root = base("OVE_FAL_QUEUE_URL", QUEUE_URL);
    let sub: Value = agent()
        .post(&format!("{root}/{endpoint}"))
        .set("Authorization", &format!("Key {key}"))
        .send_json(body)
        .map_err(|e| http_error("fal.ai", e))?
        .into_json()
        .map_err(|e| GenError::new("provider.failed", format!("fal.ai: {e}")))?;
    let field = |k: &str| sub.get(k).and_then(Value::as_str).map(str::to_string);
    let (Some(status_url), Some(response_url)) = (field("status_url"), field("response_url")) else {
        return Err(GenError::new("provider.failed", format!("fal.ai: unexpected submit reply {sub}")));
    };
    let remote = RemoteRef {
        status_url,
        response_url,
        cancel_url: field("cancel_url"),
        endpoint,
        request_id: field("request_id"),
        submitted_at: now_ms,
        output,
    };
    check_remote(&remote, &root)?;
    Ok(RemoteRef { cancel_url: remote.cancel_url.filter(|c| key_allowed(c, &root)), ..remote })
}

/// Refuses a remote handle whose status or result URL is not on fal's API domains.
fn check_remote(remote: &RemoteRef, root: &str) -> Result<()> {
    if !key_allowed(&remote.status_url, root) {
        return Err(refuse_url("status", &remote.status_url));
    }
    if !key_allowed(&remote.response_url, root) {
        return Err(refuse_url("result", &remote.response_url));
    }
    Ok(())
}

fn now_ms() -> i64 {
    ove_core::Clock::now_ms(&ove_core::SystemClock)
}

/// Follows a submitted request to its result: polls `status_url`, reads `response_url`, downloads the output. Used
/// right after [`submit`] and to resume a request a previous worker submitted; the URLs are checked again here, so a
/// tampered job file cannot send the key elsewhere. The timeout runs from [`RemoteRef::submitted_at`].
pub fn wait(model: &Model, remote: &RemoteRef, r: &mut Run) -> Result<Output> {
    let root = base("OVE_FAL_QUEUE_URL", QUEUE_URL);
    check_remote(remote, &root)?;
    let auth = format!("Key {}", r.key);
    let a = agent();
    let cancel_url = remote.cancel_url.as_deref().filter(|c| key_allowed(c, &root));
    let cancel_remote = || {
        if let Some(c) = cancel_url {
            let _ = a.put(c).set("Authorization", &auth).call();
        }
    };
    (r.progress)(Some(0.0), remote.request_id.as_deref());
    let elapsed = Duration::from_millis(u64::try_from(now_ms() - remote.submitted_at).unwrap_or(0));
    let deadline = Instant::now() + timeout().saturating_sub(elapsed);
    loop {
        if (r.cancelled)() {
            cancel_remote();
            return Err(GenError::new("cancelled", "cancelled"));
        }
        if Instant::now() >= deadline {
            cancel_remote();
            return Err(GenError::new(
                "provider.timeout",
                format!("fal.ai: no result after {} minutes; the request was cancelled", timeout().as_secs() / 60),
            ));
        }
        std::thread::sleep(poll_interval());
        let st: Value = a
            .get(&remote.status_url)
            .set("Authorization", &auth)
            .call()
            .map_err(|e| http_error("fal.ai", e))?
            .into_json()
            .map_err(|e| GenError::new("provider.failed", format!("fal.ai: {e}")))?;
        match st.get("status").and_then(Value::as_str) {
            Some("COMPLETED") => {
                if let Some(e) = st.get("error").filter(|e| !e.is_null()) {
                    return Err(GenError::new(
                        "provider.failed",
                        format!("fal.ai: {}", e.as_str().map(str::to_string).unwrap_or_else(|| e.to_string())),
                    ));
                }
                break;
            }
            Some("IN_PROGRESS") => (r.progress)(Some(0.5), None),
            Some("IN_QUEUE") => (r.progress)(Some(0.05), None),
            other => return Err(GenError::new("provider.failed", format!("fal.ai: status {other:?}"))),
        }
    }
    let result: Value = a
        .get(&remote.response_url)
        .set("Authorization", &auth)
        .call()
        .map_err(|e| http_error("fal.ai", e))?
        .into_json()
        .map_err(|e| GenError::new("provider.failed", format!("fal.ai: {e}")))?;
    let url = output_url_at(&result, remote.output.as_deref())
        .ok_or_else(|| GenError::new("provider.failed", format!("fal.ai: no output in {result}")))?;
    let (data, mime) = fetch(url, r.out_dir)?;
    let fallback = match model.kind {
        Kind::Video => "mp4",
        Kind::Image => "png",
        _ => "wav",
    };
    Ok(Output {
        ext: ext_for(&mime, url, fallback),
        data,
        details: json!({"endpoint": remote.endpoint, "requestId": remote.request_id, "seed": result.get("seed")}),
    })
}

/// Submits and follows one request ([`submit`] then [`wait`]).
pub fn run(model: &Model, req: &Request, aspect: &str, r: &mut Run) -> Result<Output> {
    let remote = submit(model, req, aspect, r.key, now_ms())?;
    wait(model, &remote, r)
}
