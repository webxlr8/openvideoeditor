//! Generation jobs: what was asked, where it goes on the timeline, and how it went. Jobs live in the project bundle
//! (`cache/jobs/<id>.json`) so any process — the app, `ove`, a background worker — can follow or finish them.
//! Outputs are saved in the bundle (`media/generated/`), owned by it.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::catalog::Kind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl Status {
    pub fn done(self) -> bool {
        matches!(self, Status::Succeeded | Status::Failed | Status::Cancelled)
    }
}

/// What to make.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Request {
    pub prompt: String,
    /// Model id from the catalog (or `fal:<endpoint>`); `None` = the kind's default.
    pub model: Option<String>,
    /// Seconds (video, music, sound effects; voice: a target the speech is not stretched to).
    pub duration: Option<f64>,
    /// `16:9`, `9:16`, `1:1`, … (image, video). Default: the project's aspect.
    pub aspect: Option<String>,
    /// First frame / reference image (path).
    pub image: Option<PathBuf>,
    /// Voice id or name (voice).
    pub voice: Option<String>,
    /// Voice settings.
    pub speed: Option<f64>,
    pub stability: Option<f64>,
    pub style: Option<f64>,
    pub negative: Option<String>,
    pub seed: Option<u64>,
    /// Instrumental only (music).
    pub instrumental: bool,
    /// Placement: timeline start (seconds) and track (name or id).
    pub start: Option<f64>,
    pub track: Option<String>,
    /// Clip name.
    pub name: Option<String>,
    /// References (images, videos, audio, frames, the source clip of an action). `image` above is the older form of
    /// one first frame / reference image and still works.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub refs: Vec<crate::refs::Ref>,
    /// Output resolution (`720p`, `1080p`, …) where the model offers a choice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    /// The model's sound on or off (models with an audio toggle); `None`: the model's default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio: Option<bool>,
    /// A draft at the model's draft resolution and rate.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub draft: bool,
    /// Target language (dubbing).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// Typed model settings by key.
    #[serde(skip_serializing_if = "serde_json::Map::is_empty")]
    pub settings: serde_json::Map<String, Value>,
    /// An AI action on a clip (see [`crate::actions`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<crate::actions::ActionRequest>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    pub kind: Kind,
    pub model: String,
    pub request: Request,
    pub status: Status,
    /// 0–1 when known.
    pub progress: Option<f64>,
    /// The placeholder item this job fills.
    pub item_id: Option<String>,
    /// Estimated cost in USD shown before starting.
    pub estimate_usd: Option<f64>,
    /// Provider request id (fal), for cancel and diagnostics.
    pub remote_id: Option<String>,
    /// The submitted fal request, saved before polling starts so another worker can resume it (see
    /// [`reap_stale_jobs`]) instead of losing a paid result.
    #[serde(default)]
    pub remote: Option<RemoteRef>,
    /// Output file, relative to the bundle.
    pub output: Option<String>,
    pub error: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    /// Process running it.
    pub worker_pid: Option<u32>,
    /// Provider-specific details (seconds generated, voice used, …).
    #[serde(default)]
    pub details: Value,
    /// Who asked for it (an agent session): the revision that fills the placeholder is recorded as theirs, so their
    /// undo reverts placeholder and fill together. Absent in jobs started by a person and in older job files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor: Option<ove_core::revision::Actor>,
    /// Over a budget: the job waits (queued, nothing placed, nothing sent) until the person confirms it in the app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub awaiting: Option<Awaiting>,
}

/// Why a job waits for the person.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Awaiting {
    /// The budgets it would exceed, in words.
    pub reasons: Vec<String>,
    /// The quote an agent confirmed, when an agent asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote_id: Option<String>,
}

/// A job waiting for the person's confirmation is given up (cancelled) after this long.
pub const AWAIT_EXPIRES_MS: i64 = 24 * 60 * 60 * 1000;

/// The person confirmed a waiting job: it becomes an ordinary queued job (the caller places its placeholder and
/// starts its worker). Refused when the job is not waiting.
pub fn confirm(bundle: &Path, id: &str, now_ms: i64) -> std::io::Result<Job> {
    let mut job =
        load(bundle, id).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, format!("no job {id}")))?;
    if job.awaiting.is_none() || job.status != Status::Queued {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("job {id} is not waiting for confirmation"),
        ));
    }
    job.awaiting = None;
    job.updated_at = now_ms;
    save(bundle, &job)?;
    Ok(job)
}

/// The person declined a waiting job: it is cancelled and nothing is spent.
pub fn decline(bundle: &Path, id: &str, now_ms: i64) -> std::io::Result<Job> {
    let mut job =
        load(bundle, id).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, format!("no job {id}")))?;
    if job.awaiting.is_none() || job.status != Status::Queued {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("job {id} is not waiting for confirmation"),
        ));
    }
    job.status = Status::Cancelled;
    job.error = Some(crate::spend::ledger::DECLINED.into());
    job.updated_at = now_ms;
    save(bundle, &job)?;
    Ok(job)
}

/// A request already queued at the provider (fal): where to poll, read the result and cancel. The URLs come from the
/// provider's reply and are checked again before the key is sent to them on resume.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteRef {
    pub status_url: String,
    pub response_url: String,
    #[serde(default)]
    pub cancel_url: Option<String>,
    /// The endpoint the request was submitted to (for the job's details).
    #[serde(default)]
    pub endpoint: String,
    #[serde(default)]
    pub request_id: Option<String>,
    /// When it was submitted (ms since the epoch); the provider timeout is measured from here, so resuming never
    /// extends it.
    pub submitted_at: i64,
    /// Where the output is in the result (the catalog mode's pointer), kept so a resumed request reads it the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
}

pub fn jobs_dir(bundle: &Path) -> PathBuf {
    bundle.join("cache").join("jobs")
}

pub fn output_dir(bundle: &Path) -> PathBuf {
    bundle.join("media").join("generated")
}

pub fn new_id(now_ms: i64) -> String {
    let mut b = [0u8; 4];
    let _ = getrandom::fill(&mut b);
    format!("g_{now_ms:x}_{}", b.iter().map(|x| format!("{x:02x}")).collect::<String>())
}

/// Refuses ids that are not plain names ([`ove_guard::is_safe_id`]): job ids become file names (job file, cancel
/// marker, output), and they come from job files in the bundle and from the command line.
pub fn check_id(id: &str) -> std::io::Result<()> {
    if ove_guard::is_safe_id(id) {
        Ok(())
    } else {
        Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("invalid job id {id:?}")))
    }
}

pub fn save(bundle: &Path, job: &Job) -> std::io::Result<()> {
    check_id(&job.id)?;
    let dir = jobs_dir(bundle);
    std::fs::create_dir_all(&dir)?;
    let tmp = dir.join(format!("{}.json.tmp", job.id));
    std::fs::write(&tmp, serde_json::to_vec_pretty(job).unwrap_or_default())?;
    std::fs::rename(tmp, dir.join(format!("{}.json", job.id)))
}

/// A job by exact id. A file whose recorded id differs from its name is ignored.
pub fn load(bundle: &Path, id: &str) -> Option<Job> {
    check_id(id).ok()?;
    let job: Job = serde_json::from_slice(&std::fs::read(jobs_dir(bundle).join(format!("{id}.json"))).ok()?).ok()?;
    (job.id == id).then_some(job)
}

/// All jobs of a project, newest first. Job files with an unsafe id, or one that differs from the file name, are
/// skipped.
pub fn list(bundle: &Path) -> Vec<Job> {
    let mut v: Vec<Job> = std::fs::read_dir(jobs_dir(bundle))
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let path = e.path();
                    let stem = path.file_stem()?.to_str()?.to_string();
                    if path.extension()? != "json" || check_id(&stem).is_err() {
                        return None;
                    }
                    let job: Job = serde_json::from_slice(&std::fs::read(&path).ok()?).ok()?;
                    (job.id == stem).then_some(job)
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|j: &Job| std::cmp::Reverse(j.created_at));
    v
}

/// A job whose id starts with `q`, in any project of `bundles`.
pub fn find<'a>(bundles: impl IntoIterator<Item = &'a Path>, q: &str) -> Option<(PathBuf, Job)> {
    bundles
        .into_iter()
        .find_map(|b| list(b).into_iter().find(|j| j.id == q || j.id.starts_with(q)).map(|j| (b.to_path_buf(), j)))
}

/// Marks a cancel request: the worker checks for this file between polls.
pub fn request_cancel(bundle: &Path, id: &str) -> std::io::Result<()> {
    check_id(id)?;
    std::fs::create_dir_all(jobs_dir(bundle))?;
    std::fs::write(jobs_dir(bundle).join(format!("{id}.cancel")), b"")
}

pub fn cancel_requested(bundle: &Path, id: &str) -> bool {
    check_id(id).is_ok() && jobs_dir(bundle).join(format!("{id}.cancel")).exists()
}

/// An unfinished job not updated for this long is given up whatever its worker (providers report progress at least
/// every few seconds while polling, and a single request times out after 5 minutes).
pub const STALE_AFTER_MS: i64 = 30 * 60_000;
/// A running job whose worker process is gone is given up once it has not been updated for this long (so a worker
/// that just started has saved its first progress).
pub const DEAD_WORKER_GRACE_MS: i64 = 60_000;

/// Whether process `pid` exists on this computer. Errs on the side of "alive" when it cannot tell.
pub fn process_alive(pid: u32) -> bool {
    if pid == std::process::id() {
        return true;
    }
    #[cfg(unix)]
    {
        let Ok(p) = libc::pid_t::try_from(pid) else { return false };
        if p <= 0 {
            return false;
        }
        // SAFETY: signal 0 sends nothing; it only checks that the process exists and may be signalled.
        let r = unsafe { libc::kill(p, 0) };
        r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let out = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        match out {
            Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).contains(&format!("\"{pid}\"")),
            _ => true,
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        true
    }
}

/// What [`reap_stale_jobs`] changed.
#[derive(Debug, Default)]
pub struct Reaped {
    /// Given up: the caller removes their pending placeholders ([`crate::place::failed_ops`]).
    pub failed: Vec<Job>,
    /// Their worker is gone but the provider request is still queued ([`Job::remote`]): set back to queued with the
    /// placeholder kept; the caller starts a worker for each, which resumes polling without a second submit.
    pub resumable: Vec<Job>,
}

impl Reaped {
    pub fn is_empty(&self) -> bool {
        self.failed.is_empty() && self.resumable.is_empty()
    }
}

/// Claims a dead worker's job for resuming, so two processes reaping at the same moment do not both start a worker.
/// The claim is per dead worker; a later death of the resumed worker can be claimed again.
fn claim_resume(bundle: &Path, id: &str, dead_pid: u32) -> bool {
    let path = jobs_dir(bundle).join(format!("{id}.resume-{dead_pid}"));
    std::fs::OpenOptions::new().write(true).create_new(true).open(path).is_ok()
}

/// Removes a finished job's resume claims.
pub(crate) fn clear_resume_claims(bundle: &Path, id: &str) {
    let prefix = format!("{id}.resume-");
    if let Ok(rd) = std::fs::read_dir(jobs_dir(bundle)) {
        for e in rd.flatten() {
            if e.file_name().to_str().is_some_and(|n| n.starts_with(&prefix)) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

/// Settles unfinished jobs that their worker will never finish: a running job whose worker process is gone (after
/// [`DEAD_WORKER_GRACE_MS`] without an update) becomes resumable when its provider request is still queued
/// ([`Job::remote`]) and failed otherwise; any queued or running job not updated for [`STALE_AFTER_MS`] fails.
pub fn reap_stale_jobs(bundle: &Path, now_ms: i64) -> Reaped {
    let mut reaped = Reaped::default();
    for mut job in list(bundle).into_iter().filter(|j| !j.status.done()) {
        let idle = now_ms - job.updated_at;
        if job.awaiting.is_some() {
            // Waiting for the person: nothing runs, so nothing is stale until the wait expires.
            if idle > AWAIT_EXPIRES_MS {
                job.status = Status::Cancelled;
                job.error = Some("not confirmed within a day; nothing was spent".into());
                job.updated_at = now_ms;
                if save(bundle, &job).is_ok() {
                    reaped.failed.push(job);
                }
            }
            continue;
        }
        let dead_pid = job.worker_pid.filter(|_| job.status == Status::Running && idle > DEAD_WORKER_GRACE_MS);
        let dead = dead_pid.is_some_and(|p| !process_alive(p));
        let stale = idle > STALE_AFTER_MS;
        if !(dead || stale) {
            continue;
        }
        if dead && !stale && job.remote.is_some() {
            if !claim_resume(bundle, &job.id, dead_pid.unwrap_or_default()) {
                continue;
            }
            job.status = Status::Queued;
            job.worker_pid = None;
            job.updated_at = now_ms;
            if save(bundle, &job).is_ok() {
                tracing::info!(job = %job.id, "generation worker gone; the queued provider request will be resumed");
                reaped.resumable.push(job);
            }
            continue;
        }
        job.status = Status::Failed;
        job.error = Some(if dead {
            "the generation stopped before finishing (the program running it closed or crashed)".into()
        } else {
            format!("no progress for {} minutes; given up", STALE_AFTER_MS / 60_000)
        });
        job.updated_at = now_ms;
        if save(bundle, &job).is_ok() {
            tracing::warn!(job = %job.id, "generation job given up: {}", job.error.as_deref().unwrap_or(""));
            reaped.failed.push(job);
        }
    }
    reaped
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(id: &str) -> Job {
        Job {
            id: id.into(),
            kind: Kind::Image,
            model: "m".into(),
            request: Request::default(),
            status: Status::Queued,
            progress: None,
            item_id: None,
            estimate_usd: None,
            remote_id: None,
            remote: None,
            output: None,
            error: None,
            created_at: 0,
            updated_at: 0,
            worker_pid: None,
            details: Value::Null,
            actor: None,
            awaiting: None,
        }
    }

    #[test]
    fn ids_cannot_escape_the_jobs_folder() {
        let d = tempfile::tempdir().unwrap();
        let bundle = d.path().join("p.ove");
        for id in ["../../x", "..", "a/b", "a\\b", "", "x.y"] {
            assert!(request_cancel(&bundle, id).is_err(), "{id:?}");
            assert!(!cancel_requested(&bundle, id));
            assert!(load(&bundle, id).is_none());
            assert!(save(&bundle, &job(id)).is_err());
        }
        assert!(!d.path().join("x.cancel").exists() && !bundle.join("x.cancel").exists());

        save(&bundle, &job("g_1")).unwrap();
        request_cancel(&bundle, "g_1").unwrap();
        assert!(cancel_requested(&bundle, "g_1"));
        assert_eq!(load(&bundle, "g_1").unwrap().id, "g_1");

        // A job file from elsewhere whose recorded id is a path is ignored by load and list.
        let evil = serde_json::to_vec(&job("../../evil")).unwrap();
        std::fs::write(jobs_dir(&bundle).join("g_2.json"), &evil).unwrap();
        assert!(load(&bundle, "g_2").is_none());
        assert_eq!(list(&bundle).iter().map(|j| j.id.as_str()).collect::<Vec<_>>(), ["g_1"]);
    }

    /// The id of a process that has exited.
    fn dead_pid() -> u32 {
        let exe = std::env::current_exe().unwrap();
        let mut child = std::process::Command::new(exe)
            .arg("--list")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        child.wait().unwrap();
        pid
    }

    #[test]
    fn stale_and_orphaned_jobs_are_failed() {
        let d = tempfile::tempdir().unwrap();
        let bundle = d.path();
        let now = 10 * STALE_AFTER_MS;
        let put = |id: &str, status: Status, pid: Option<u32>, idle_ms: i64| {
            let mut j = job(id);
            j.status = status;
            j.worker_pid = pid;
            j.updated_at = now - idle_ms;
            save(bundle, &j).unwrap();
        };
        let gone = dead_pid();
        assert!(!process_alive(gone));
        assert!(process_alive(std::process::id()));
        put("g_dead", Status::Running, Some(gone), 2 * 60_000);
        put("g_dead_but_just_started", Status::Running, Some(gone), 5_000);
        put("g_alive", Status::Running, Some(std::process::id()), 2 * 60_000);
        put("g_alive_but_silent", Status::Running, Some(std::process::id()), STALE_AFTER_MS + 1);
        put("g_queued_forever", Status::Queued, None, STALE_AFTER_MS + 1);
        put("g_done", Status::Succeeded, Some(gone), STALE_AFTER_MS + 1);

        let r = reap_stale_jobs(bundle, now);
        assert!(r.resumable.is_empty());
        let mut reaped: Vec<String> = r.failed.into_iter().map(|j| j.id).collect();
        reaped.sort();
        assert_eq!(reaped, ["g_alive_but_silent", "g_dead", "g_queued_forever"]);
        let dead = load(bundle, "g_dead").unwrap();
        assert_eq!(dead.status, Status::Failed);
        assert!(dead.error.unwrap().contains("stopped before finishing"));
        assert_eq!(load(bundle, "g_alive").unwrap().status, Status::Running);
        assert_eq!(load(bundle, "g_dead_but_just_started").unwrap().status, Status::Running);
        assert_eq!(load(bundle, "g_done").unwrap().status, Status::Succeeded);
        assert!(reap_stale_jobs(bundle, now).is_empty(), "reaping is idempotent");
    }
    #[test]
    fn dead_worker_with_a_queued_remote_request_is_resumable() {
        let d = tempfile::tempdir().unwrap();
        let bundle = d.path();
        let now = 10 * STALE_AFTER_MS;
        let gone = dead_pid();
        let remote = RemoteRef {
            status_url: "https://queue.fal.run/fal-ai/x/requests/r1/status".into(),
            response_url: "https://queue.fal.run/fal-ai/x/requests/r1".into(),
            cancel_url: None,
            endpoint: "fal-ai/x".into(),
            request_id: Some("r1".into()),
            submitted_at: now - 2 * 60_000,
            output: None,
        };
        let put = |id: &str, remote: Option<RemoteRef>, idle_ms: i64| {
            let mut j = job(id);
            j.status = Status::Running;
            j.worker_pid = Some(gone);
            j.item_id = Some(format!("i_{id}"));
            j.remote = remote;
            j.updated_at = now - idle_ms;
            save(bundle, &j).unwrap();
        };
        put("g_remote", Some(remote.clone()), 2 * 60_000);
        put("g_local", None, 2 * 60_000);
        put("g_remote_stale", Some(remote.clone()), STALE_AFTER_MS + 1);

        let r = reap_stale_jobs(bundle, now);
        let ids = |v: &[Job]| {
            let mut v: Vec<String> = v.iter().map(|j| j.id.clone()).collect();
            v.sort();
            v
        };
        assert_eq!(ids(&r.resumable), ["g_remote"]);
        assert_eq!(ids(&r.failed), ["g_local", "g_remote_stale"]);
        let resumed = load(bundle, "g_remote").unwrap();
        assert_eq!(resumed.status, Status::Queued);
        assert_eq!(resumed.worker_pid, None);
        assert_eq!(resumed.remote, Some(remote));
        assert_eq!(resumed.item_id.as_deref(), Some("i_g_remote"), "the placeholder is kept");
        assert!(resumed.error.is_none());
        assert_eq!(load(bundle, "g_local").unwrap().status, Status::Failed);
        assert!(reap_stale_jobs(bundle, now).is_empty(), "a resumable job is handed out once");

        // Two processes reaping the same death: only one claims it.
        let mut j = load(bundle, "g_remote").unwrap();
        j.status = Status::Running;
        j.worker_pid = Some(gone);
        save(bundle, &j).unwrap();
        assert!(reap_stale_jobs(bundle, now + 2 * 60_000).is_empty(), "already claimed for this worker");
        clear_resume_claims(bundle, "g_remote");
        assert_eq!(reap_stale_jobs(bundle, now + 2 * 60_000).resumable.len(), 1);
    }
}
