//! The spend ledger and budgets (D5).
//!
//! The ledger is the project's job records (`cache/jobs/*.json`): each paid call is a job with its estimate, who
//! asked for it and how it ended (queued, running, done, failed, cancelled, waiting for confirmation, declined). There
//! is no second store: a job is written before anything is spent and kept after it ends. The ledger holds estimates,
//! not the provider's bill; the provider's usage page has the bill.
//!
//! Budgets are settings of the person in `generation.json` (the generation settings file `ove` and `ove mcp` read):
//! `sessionCapUsd` (per agent session, existing) and `projectBudgetsUsd` (per project id). A call that would take a
//! project or a session above its budget waits for the person's confirmation in the app, whoever asked for it.

use std::path::Path;

use serde::Serialize;
use serde_json::{Value, json};

use crate::job::{Job, Status};

/// One ledger line.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub job_id: String,
    pub kind: String,
    pub model: String,
    /// `done`, `failed`, `cancelled`, `queued`, `running`, `needsConfirmation` or `declined`.
    pub status: String,
    pub estimate_usd: Option<f64>,
    /// Who asked: `you`, or the agent's client name / kind.
    pub by: String,
    /// The action on a clip, when it was one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    pub created_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The status word of a job in the ledger and in tool results.
pub fn status_word(j: &Job) -> &'static str {
    if j.awaiting.is_some() && j.status == Status::Queued {
        return "needsConfirmation";
    }
    match j.status {
        Status::Queued => "queued",
        Status::Running => "running",
        Status::Succeeded => "done",
        Status::Failed => "failed",
        Status::Cancelled if j.error.as_deref() == Some(DECLINED) => "declined",
        Status::Cancelled => "cancelled",
    }
}

/// The error a declined job records.
pub const DECLINED: &str = "declined: the person did not confirm this spend";

fn by(j: &Job) -> String {
    match &j.actor {
        None => "you".into(),
        Some(a) => a.client.clone().unwrap_or_else(|| a.kind.as_str().to_string()),
    }
}

/// The project's ledger, newest first.
pub fn entries(bundle: &Path) -> Vec<Entry> {
    crate::job::list(bundle)
        .iter()
        .map(|j| Entry {
            job_id: j.id.clone(),
            kind: j.kind.as_str().into(),
            model: j.model.clone(),
            status: status_word(j).into(),
            estimate_usd: j.estimate_usd,
            by: by(j),
            action: j.request.action.as_ref().map(|a| a.kind.clone()),
            created_at: j.created_at,
            error: j.error.clone(),
        })
        .collect()
}

/// Whether a job's estimate counts as spent: it was sent (or is about to be) and did not fail or get cancelled.
pub fn counts(j: &Job) -> bool {
    j.awaiting.is_none() && matches!(j.status, Status::Queued | Status::Running | Status::Succeeded)
}

/// What the project has spent, by the estimates of the jobs that count.
pub fn spent_usd(bundle: &Path) -> f64 {
    let v: f64 = crate::job::list(bundle).iter().filter(|j| counts(j)).filter_map(|j| j.estimate_usd).sum();
    (v * 1000.0).round() / 1000.0
}

/// The totals of a ledger: (counted spend, failed or cancelled estimates).
pub fn totals(entries: &[Entry]) -> (f64, f64) {
    let mut spent = 0.0;
    let mut not_billed = 0.0;
    for e in entries {
        let v = e.estimate_usd.unwrap_or(0.0);
        match e.status.as_str() {
            "done" | "queued" | "running" => spent += v,
            "failed" | "cancelled" => not_billed += v,
            _ => {}
        }
    }
    ((spent * 1000.0).round() / 1000.0, (not_billed * 1000.0).round() / 1000.0)
}

const SETTINGS_FILE: &str = "generation.json";

fn read(config: &Path) -> Value {
    std::fs::read(config.join(SETTINGS_FILE))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

/// The person's budget for a project (USD); `None`: no budget.
pub fn project_budget(config: Option<&Path>, project_id: &str) -> Option<f64> {
    read(config?)
        .get("projectBudgetsUsd")
        .and_then(|b| b.get(project_id))
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v >= 0.0)
}

/// Sets or removes (`None`) a project's budget; keeps the file's other settings. Returns it as saved (cents).
pub fn set_project_budget(config: &Path, project_id: &str, usd: Option<f64>) -> Result<Option<f64>, String> {
    if let Some(v) = usd
        && !(v.is_finite() && (0.0..=100_000.0).contains(&v))
    {
        return Err("A project budget is an amount from $0 to $100,000.".into());
    }
    let usd = usd.map(|v| (v * 100.0).round() / 100.0);
    let mut v = read(config);
    if !v["projectBudgetsUsd"].is_object() {
        v["projectBudgetsUsd"] = json!({});
    }
    match usd {
        Some(x) => v["projectBudgetsUsd"][project_id] = json!(x),
        None => {
            if let Some(m) = v["projectBudgetsUsd"].as_object_mut() {
                m.remove(project_id);
            }
        }
    }
    std::fs::create_dir_all(config).map_err(|e| e.to_string())?;
    let path = config.join(SETTINGS_FILE);
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(&v).unwrap_or_default())
        .and_then(|()| std::fs::rename(&tmp, &path))
        .map_err(|e| e.to_string())?;
    Ok(usd)
}

/// An exclusive lock on a project's spending, across processes (the app, `ove`, every `ove mcp`): held from the last
/// budget check until the job that spends is saved, so two requests approved at the same moment cannot both pass a
/// budget that only one of them fits. A lock file older than [`BudgetLock::STALE_MS`] (its holder died) is taken
/// over.
#[derive(Debug)]
pub struct BudgetLock {
    path: std::path::PathBuf,
}

impl BudgetLock {
    pub const STALE_MS: u128 = 30_000;
    const WAIT: std::time::Duration = std::time::Duration::from_secs(60);

    pub fn acquire(bundle: &Path) -> std::io::Result<BudgetLock> {
        let dir = crate::job::jobs_dir(bundle);
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("budget.lock");
        let deadline = std::time::Instant::now() + Self::WAIT;
        loop {
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(_) => return Ok(BudgetLock { path }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    let stale = std::fs::metadata(&path)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.elapsed().ok())
                        .is_some_and(|age| age.as_millis() > Self::STALE_MS);
                    if stale {
                        let _ = std::fs::remove_file(&path);
                        continue;
                    }
                    if std::time::Instant::now() >= deadline {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::TimedOut,
                            "another request holds the project's spending lock",
                        ));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                Err(e) => return Err(e),
            }
        }
    }
}

impl Drop for BudgetLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// A spend checked against the budgets.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetCheck {
    pub estimate_usd: f64,
    pub project_spent_usd: f64,
    pub project_budget_usd: Option<f64>,
    pub session_spent_usd: Option<f64>,
    pub session_cap_usd: Option<f64>,
    /// Why it is over budget (empty: within every budget).
    pub over: Vec<String>,
}

impl BudgetCheck {
    pub fn over_budget(&self) -> bool {
        !self.over.is_empty()
    }
}

/// Checks `estimate` against the project's budget (its ledger) and, for an agent, its session's cap.
pub fn check(
    bundle: &Path,
    config: Option<&Path>,
    project_id: &str,
    estimate: f64,
    session: Option<(f64, f64)>,
) -> BudgetCheck {
    let spent = spent_usd(bundle);
    let budget = project_budget(config, project_id);
    let mut over = Vec::new();
    if let Some(b) = budget
        && spent + estimate > b + 1e-9
    {
        over.push(format!("the project's spend would be ${:.2}, above its budget of ${b:.2}", spent + estimate));
    }
    if let Some((s, cap)) = session
        && s + estimate > cap + 1e-9
    {
        over.push(format!("this session's spend would be ${:.2}, above its cap of ${cap:.2}", s + estimate));
    }
    BudgetCheck {
        estimate_usd: estimate,
        project_spent_usd: spent,
        project_budget_usd: budget,
        session_spent_usd: session.map(|s| s.0),
        session_cap_usd: session.map(|s| s.1),
        over,
    }
}
