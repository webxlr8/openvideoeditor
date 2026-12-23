//! `ove generate …`: images, video, voice, music and sound effects with the user's own provider keys (change 14).
//!
//! Nothing is spent without `--yes` (or `--dry-run` to see the plan and estimate). A pending placeholder goes on the
//! timeline first (one revision); the job runs in this process (default) or a background worker (`--no-wait`), and
//! when it finishes the output is saved in the bundle and the placeholder filled (another revision). Both edits go
//! through the running app when it has the project open.

use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::{Args, Subcommand};
use ove_generate::keys::{KeyStore, OsKeyStore};
use ove_generate::{Job, Kind, Provider, Request, Status};
use serde_json::{Value, json};

use crate::common::{Ctx, Fail, Out, edit, now_ms, via};

#[derive(Args, Clone)]
pub struct GenArgs {
    /// Project name, id or bundle path.
    pub project: String,
    /// What to make (for voice: the text to speak).
    pub prompt: String,
    /// Model id (`ove generate models`); any fal endpoint as fal:<owner>/<model>.
    #[arg(long)]
    pub model: Option<String>,
    /// Seconds of output (video, music, sound effects; image clip length).
    #[arg(long)]
    pub duration: Option<f64>,
    /// 16:9, 9:16, 1:1, … (default: the project's).
    #[arg(long)]
    pub aspect: Option<String>,
    /// First frame / reference image.
    #[arg(long)]
    pub image: Option<PathBuf>,
    /// Voice name or id (voice).
    #[arg(long)]
    pub voice: Option<String>,
    /// Speaking rate, 1 is normal (voice).
    #[arg(long)]
    pub speed: Option<f64>,
    /// How steady the delivery is, 0 to 1 (voice).
    #[arg(long)]
    pub stability: Option<f64>,
    /// How strongly the voice's style is exaggerated, 0 to 1 (voice).
    #[arg(long)]
    pub style: Option<f64>,
    /// What to avoid (models that support it).
    #[arg(long)]
    pub negative: Option<String>,
    /// Random seed, to repeat a result (models that support it).
    #[arg(long)]
    pub seed: Option<u64>,
    /// No vocals (music).
    #[arg(long)]
    pub instrumental: bool,
    /// Timeline start in seconds (default: after the last clip on the track).
    #[arg(long)]
    pub start: Option<f64>,
    /// Track name or id (default: Overlay for images and video, Audio for sound).
    #[arg(long)]
    pub track: Option<String>,
    /// Clip name.
    #[arg(long)]
    pub name: Option<String>,
    /// Confirm spending (required to start).
    #[arg(short, long)]
    pub yes: bool,
    /// Show the plan and estimate; spend nothing.
    #[arg(long)]
    pub dry_run: bool,
    /// Return once started; a background worker finishes the job (`ove generate status <job>`).
    #[arg(long)]
    pub no_wait: bool,
}

/// `ove generate action <kind> <project> --item <id>` (extend-ai-generation-actions D8).
#[derive(Args, Clone)]
pub struct ActionArgs {
    /// upscale, reframe, lipsync, edit, rerun, enhance, v2sfx, v2music, dub, cleanup, voicechange or voiceclone.
    pub kind: String,
    /// Project name, id or bundle path.
    pub project: String,
    /// The clip to change.
    #[arg(long)]
    pub item: String,
    /// A catalog model that does this action (default: the first one).
    #[arg(long)]
    pub model: Option<String>,
    /// Swap the clip's media when done (keeps its speed, transform, effects and volume) instead of placing a take.
    #[arg(long)]
    pub replace: bool,
    /// Send only the clip's visible range (the default).
    #[arg(long, conflicts_with = "whole_media")]
    pub range_only: bool,
    /// Send the clip's whole media instead of its visible range.
    #[arg(long)]
    pub whole_media: bool,
    /// What to do (edit), or a hint for the model (other actions).
    #[arg(long)]
    pub prompt: Option<String>,
    /// The new speech for lip sync: a media id of the project or a file.
    #[arg(long)]
    pub audio: Option<String>,
    /// Target language for dubbing (es, de, …).
    #[arg(long)]
    pub language: Option<String>,
    /// Voice for the voice changer.
    #[arg(long)]
    pub voice: Option<String>,
    /// Target aspect ratio (reframe).
    #[arg(long)]
    pub aspect: Option<String>,
    /// Output resolution where the model offers a choice (480p, 720p, …).
    #[arg(long)]
    pub resolution: Option<String>,
    #[arg(long)]
    pub seed: Option<u64>,
    /// A cheaper draft at the model's draft resolution (enhance it later).
    #[arg(long)]
    pub draft: bool,
    /// Voice clone: you have the right to clone this voice.
    #[arg(long)]
    pub consent: bool,
    /// Voice clone: the new voice's name.
    #[arg(long)]
    pub name: Option<String>,
    /// Confirm spending (required to start).
    #[arg(short, long)]
    pub yes: bool,
    /// Show the plan and estimate; spend nothing.
    #[arg(long)]
    pub dry_run: bool,
    /// Return once started; a background worker finishes the job.
    #[arg(long)]
    pub no_wait: bool,
}

/// `ove generate transition <project> --track <id> --at <seconds>`.
#[derive(Args, Clone)]
pub struct TransitionArgs {
    /// Project name, id or bundle path.
    pub project: String,
    /// The video track with the gap or cut (id or name).
    #[arg(long)]
    pub track: String,
    /// A time inside the gap, or the cut (seconds).
    #[arg(long)]
    pub at: f64,
    /// Fit the result to the gap by `trim` (default, no distortion) or `speed`.
    #[arg(long)]
    pub fit: Option<String>,
    /// Model id (`ove generate models --kind video`).
    #[arg(long)]
    pub model: Option<String>,
    /// What should happen between the two frames.
    #[arg(long)]
    pub prompt: Option<String>,
    /// Confirm spending (required to start).
    #[arg(short, long)]
    pub yes: bool,
    /// Show the plan and estimate; spend nothing.
    #[arg(long)]
    pub dry_run: bool,
    /// Return once started; a background worker finishes the job (`ove generate status <job>`).
    #[arg(long)]
    pub no_wait: bool,
}

#[derive(Subcommand)]
pub enum GenerateCmd {
    /// A still image placed as a clip.
    Image(GenArgs),
    /// A video clip (text to video, or from a first frame with --image).
    Video(GenArgs),
    /// Speech from text (ElevenLabs).
    Voice(GenArgs),
    /// Music from a description.
    Music(GenArgs),
    /// A sound effect from a description.
    Sfx(GenArgs),
    /// An AI action on a clip: the result lands as a take above it, on an audio lane, or replaces its media.
    Action(ActionArgs),
    /// Fill a gap (at most 15 s) or bridge a cut with a generated clip from the frames before and after.
    Transition(TransitionArgs),
    /// A job's status; --wait until it finishes, --cancel to stop it.
    Status {
        /// The job id (from the generate command or `ove generate list`).
        job: String,
        /// Return when the job has finished.
        #[arg(long)]
        wait: bool,
        /// Ask the job to stop; its placeholder is removed when it stops.
        #[arg(long)]
        cancel: bool,
    },
    /// Jobs of a project, newest first.
    List {
        /// Project name, id or bundle path.
        project: String,
    },
    /// Models with provider, kind, durations, aspects, list price, modes and actions (the catalog).
    Models {
        #[arg(long)]
        kind: Option<String>,
        /// Check for a newer signed catalog now (Settings → Generation → Model catalog).
        #[arg(long)]
        refresh: bool,
    },
    /// Voices in the ElevenLabs account.
    Voices {
        #[arg(long)]
        search: Option<String>,
    },
    /// Provider keys: status, set (reads the key from stdin), clear.
    Key {
        #[command(subcommand)]
        cmd: KeyCmd,
    },
    /// Runs a job (the background worker).
    #[command(hide = true, name = "_run")]
    Run { bundle: PathBuf, job: String },
}

#[derive(Subcommand)]
pub enum KeyCmd {
    Status,
    /// Store a key in the system credential store (`echo $KEY | ove generate key set fal`).
    Set {
        provider: String,
    },
    Clear {
        provider: String,
    },
}

fn provider(s: &str) -> Result<Provider, Fail> {
    Provider::parse(s)
        .ok_or_else(|| Fail::new("provider.unknown", format!("unknown provider {s} (fal, openai, elevenlabs, pexels)")))
}

fn request(a: &GenArgs) -> Request {
    Request {
        prompt: a.prompt.clone(),
        model: a.model.clone(),
        duration: a.duration,
        aspect: a.aspect.clone(),
        image: a.image.as_ref().map(|p| dunce::canonicalize(p).unwrap_or_else(|_| p.clone())),
        voice: a.voice.clone(),
        speed: a.speed,
        stability: a.stability,
        style: a.style,
        negative: a.negative.clone(),
        seed: a.seed,
        instrumental: a.instrumental,
        start: a.start,
        track: a.track.clone(),
        name: a.name.clone(),
        ..Default::default()
    }
}

fn job_json(j: &Job) -> Value {
    serde_json::to_value(j).unwrap_or(Value::Null)
}

fn job_text(j: &Job) -> String {
    let mut s = format!(
        "{} {} {} ({})",
        j.id,
        j.kind.as_str(),
        match j.status {
            Status::Queued => "queued",
            Status::Running => "running",
            Status::Succeeded => "done",
            Status::Failed => "failed",
            Status::Cancelled => "cancelled",
        },
        j.model
    );
    if let Some(p) = j.progress.filter(|_| !j.status.done()) {
        s.push_str(&format!(" {:.0}%", p * 100.0));
    }
    if let Some(o) = &j.output {
        s.push_str(&format!(" → {o}"));
    }
    if let Some(e) = &j.error {
        s.push_str(&format!(": {e}"));
    }
    s
}

fn money(v: Option<f64>) -> String {
    v.map(|x| format!("≈ ${x:.3}")).unwrap_or_else(|| "cost unknown".into())
}

fn start(ctx: &Ctx, kind: Kind, a: &GenArgs) -> Out {
    let req = request(a);
    if let Some(img) = &req.image
        && !img.is_file()
    {
        return Err(Fail::new("file.notFound", format!("{} is not a file", img.display())));
    }
    start_with(ctx, kind, &a.project, req, Flags { yes: a.yes, dry_run: a.dry_run, no_wait: a.no_wait })
}

/// The spend flags of a generation command.
#[derive(Clone, Copy)]
struct Flags {
    yes: bool,
    dry_run: bool,
    no_wait: bool,
}

fn action_req(ctx: &Ctx, a: &ActionArgs) -> Result<Request, Fail> {
    let mut refs = Vec::new();
    if let Some(audio) = &a.audio {
        let p = ctx.read(&a.project)?;
        let r = if p.doc().project.media.contains_key(audio) {
            ove_generate::refs::Ref { media: Some(audio.clone()), ..Default::default() }
        } else {
            let path = dunce::canonicalize(audio).map_err(|e| Fail::new("file.notFound", format!("{audio}: {e}")))?;
            ove_generate::refs::Ref { path: Some(path), ..Default::default() }
        };
        refs.push(ove_generate::refs::Ref { role: Some(ove_generate::refs::Role::Audio), ..r });
    }
    Ok(Request {
        prompt: a.prompt.clone().unwrap_or_default(),
        model: a.model.clone(),
        aspect: a.aspect.clone(),
        resolution: a.resolution.clone(),
        voice: a.voice.clone(),
        language: a.language.clone(),
        seed: a.seed,
        draft: a.draft,
        refs,
        action: Some(ove_generate::actions::ActionRequest {
            kind: a.kind.clone(),
            item_id: a.item.clone(),
            replace: a.replace,
            range_only: !a.whole_media,
            consent: a.consent,
            ..Default::default()
        }),
        ..Default::default()
    })
}

/// `ove generate action`: a voice clone runs at once (it needs --consent); every other action is a paid job.
fn action(ctx: &Ctx, a: &ActionArgs) -> Out {
    let req = action_req(ctx, a)?;
    if a.kind == "voiceclone" {
        return voice_clone(ctx, a, req);
    }
    start_with(ctx, Kind::Video, &a.project, req, Flags { yes: a.yes, dry_run: a.dry_run, no_wait: a.no_wait })
}

/// A voice clone from the command line never runs on `--yes`: an agent with a shell could pass it. It needs
/// `--consent`, and then waits as a job for the person to confirm it in the app (Generate panel), which runs the clone.
fn voice_clone(ctx: &Ctx, a: &ActionArgs, req: Request) -> Out {
    let act = req.action.clone().unwrap_or_default();
    ove_generate::actions::check_consent(&act).map_err(|e| Fail::new(&e.code, e.message))?;
    let bundle = ctx.find(&a.project)?;
    let doc = ctx.read(&a.project)?.doc().clone();
    let clone = ove_generate::actions::available(&doc, &act.item_id)
        .map_err(|e| Fail::new("item.notFound", e))?
        .into_iter()
        .find(|x| x.kind == "voiceclone")
        .ok_or_else(|| Fail::new("action.unavailable", "no voice clone action"))?;
    if let Some(why) = clone.reason {
        return Err(Fail::new("action.unavailable", format!("Clone this voice: {why}")));
    }
    let name = a.name.clone().unwrap_or_else(|| "Cloned voice".into());
    let now = now_ms();
    let job = Job {
        id: ove_generate::job::new_id(now),
        kind: Kind::Voice,
        model: "elevenlabs:voice-clone".into(),
        request: Request { prompt: format!("voice clone: {name}"), name: Some(name.clone()), ..req },
        status: Status::Queued,
        progress: None,
        item_id: None,
        estimate_usd: Some(0.0),
        remote_id: None,
        remote: None,
        output: None,
        error: None,
        created_at: now,
        updated_at: now,
        worker_pid: None,
        details: json!({"consent": true}),
        actor: ctx.tools.borrow().inner.actor.clone(),
        awaiting: Some(ove_generate::job::Awaiting {
            reasons: vec!["cloning a voice needs the person's confirmation in the app".into()],
            quote_id: None,
        }),
    };
    ove_generate::job::save(&bundle, &job).map_err(|e| Fail::new("file.unwritable", e.to_string()))?;
    let _ = ove_tools::ctx::ToolCtx::app(
        &mut *ctx.tools.borrow_mut(),
        "generation_waiting",
        json!({"bundle": bundle, "jobId": job.id}),
    );
    let mut v = job_json(&job);
    v["needsConfirmation"] = json!(true);
    Ok((
        v,
        format!(
            "needs confirmation: cloning the voice “{name}” waits for the person to confirm job {} in the app; nothing was sent",
            job.id
        ),
    ))
}

fn transition(ctx: &Ctx, a: &TransitionArgs) -> Out {
    let req = Request {
        prompt: a.prompt.clone().unwrap_or_default(),
        model: a.model.clone(),
        action: Some(ove_generate::actions::ActionRequest {
            kind: "transition".into(),
            track_id: Some(a.track.clone()),
            at: Some(a.at),
            fit: a.fit.clone(),
            ..Default::default()
        }),
        ..Default::default()
    };
    start_with(ctx, Kind::Video, &a.project, req, Flags { yes: a.yes, dry_run: a.dry_run, no_wait: a.no_wait })
}

fn start_with(ctx: &Ctx, kind: Kind, project: &str, req: Request, f: Flags) -> Out {
    let item_id = format!("i_gen_{:x}", now_ms());
    let p = ctx.read(project)?;
    // The command line is an agent's way in too: it sends only the project's own media or files in its folder.
    let mut req = req;
    let uploads = ove_tools::tools::generate::agent_files(p.doc(), &ctx.find(project)?, &mut req)?;
    let req = req;
    let plan =
        ove_generate::place::plan_job(p.doc(), kind, &req, &item_id).map_err(|e| Fail::new("generate.invalid", e))?;
    let project_id = p.doc().project.id.clone();
    let kind = plan.kind;
    let mut plan_v = serde_json::to_value(&plan).unwrap_or(Value::Null);
    plan_v["uploads"] = json!(uploads);
    let summary = format!(
        "{} with {} ({}, {:.1} s) on {} at {:.2} s — {} (billed by {})",
        kind.as_str(),
        plan.model.label,
        plan.aspect,
        plan.seconds,
        plan.track_id,
        plan.start,
        money(plan.estimate_usd),
        plan.model.provider.label()
    ) + &if uploads.is_empty() {
        String::new()
    } else {
        format!("; sends {} to {}", uploads.join(", "), plan.model.provider.label())
    };
    let check = ove_generate::spend::ledger::check(
        &ctx.find(project)?,
        ove_tools::session::config_dir().as_deref(),
        &project_id,
        plan.estimate_usd.unwrap_or(0.0),
        None,
    );
    if f.dry_run {
        return Ok((
            json!({"plan": plan_v, "dryRun": true, "overBudget": check.over, "needsConfirmation": check.over_budget()}),
            format!("would generate {summary}"),
        ));
    }
    if !f.yes {
        return Err(Fail::new(
            "confirm.required",
            format!(
                "this spends money on your {} account: {summary}. Run again with --yes",
                plan.model.provider.label()
            ),
        )
        .details(json!({"plan": plan_v})));
    }
    let store = OsKeyStore;
    if store.get(plan.model.provider).is_none() {
        return Err(Fail::new(
            "key.missing",
            format!(
                "no {} API key: `ove generate key set {}` (reads it from stdin), set {}, or add it in the app's Settings",
                plan.model.provider.label(),
                plan.model.provider.id(),
                ove_generate::keys::env_var(plan.model.provider)
            ),
        ));
    }
    if check.over_budget() {
        // Over the project's budget: the job waits for the person in the app; nothing is placed or sent.
        let bundle = ctx.find(project)?;
        let mut job = ove_generate::new_job(&plan, &plan.request, &ove_generate::job::new_id(now_ms()), now_ms());
        job.awaiting = Some(ove_generate::job::Awaiting { reasons: check.over.clone(), quote_id: None });
        ove_generate::job::save(&bundle, &job).map_err(|e| Fail::new("file.unwritable", e.to_string()))?;
        let mut v = job_json(&job);
        v["needsConfirmation"] = json!(true);
        return Ok((
            v,
            format!(
                "needs confirmation: {} is over budget ({}); confirm or decline job {} in the app. Nothing was spent.",
                summary,
                check.over.join("; "),
                job.id
            ),
        ));
    }
    // Placeholder (re-planned on the document the edit is applied to).
    let (job, bundle, how) = edit(ctx, project, |w| {
        let plan = ove_generate::place::plan_job(w.doc(), kind, &req, &item_id)
            .map_err(|e| Fail::new("generate.invalid", e))?;
        let job = ove_generate::new_job(&plan, &plan.request, &ove_generate::job::new_id(now_ms()), now_ms());
        w.apply(plan.ops.clone(), format!("generate {}: placeholder", kind.as_str()))?;
        ove_generate::job::save(w.bundle(), &job).map_err(|e| Fail::new("file.unwritable", e.to_string()))?;
        Ok((job, w.bundle().to_path_buf(), via(w)))
    })?;
    if f.no_wait {
        spawn_worker(ctx, &bundle, &job.id)?;
        let mut v = job_json(&job);
        v["started"] = json!(true);
        return Ok((
            v,
            format!("started {} — {summary}{how}; `ove generate status {} --wait` to follow", job.id, job.id),
        ));
    }
    let done = run_job(ctx, &bundle, &job.id)?;
    let text = job_text(&done);
    if done.status != Status::Succeeded {
        return Err(Fail::new("generate.failed", text).details(job_json(&done)));
    }
    Ok((job_json(&done), format!("{text}{how}")))
}

/// Starts a background worker (`ove generate _run`) for a saved job.
fn spawn_worker(ctx: &Ctx, bundle: &Path, id: &str) -> Result<(), Fail> {
    spawn_worker_in(&ctx.root, bundle, id)
}

/// The generation worker that agent tools start (`ove generate _run` in the background), for the library at `root`.
pub fn runner(root: PathBuf) -> ove_tools::bundle::Runner {
    std::sync::Arc::new(move |bundle: &Path, id: &str| spawn_worker_in(&root, bundle, id))
}

fn spawn_worker_in(root: &Path, bundle: &Path, id: &str) -> Result<(), Fail> {
    let exe = std::env::current_exe().map_err(|e| Fail::new("worker.failed", e.to_string()))?;
    std::process::Command::new(exe)
        .arg("--library")
        .arg(root)
        .args(["generate", "_run"])
        .arg(bundle)
        .arg(id)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| Fail::new("worker.failed", format!("could not start the background worker: {e}")))
}

/// Runs a saved job and applies its result (or removes the placeholder when it failed). The finishing edit is
/// recorded as the job's actor: the agent that asked for it, when an agent did.
pub fn run_job(ctx: &Ctx, bundle: &Path, id: &str) -> Result<Job, Fail> {
    ove_tools::tools::generate::run_job(&mut *ctx.tools.borrow_mut(), bundle, id, &OsKeyStore)
}

/// Settles the project's jobs whose worker is gone (or that stopped making progress): a fal request still queued at
/// the provider gets a new background worker that resumes it (no second submit); the rest fail and their pending
/// placeholders are removed, so they neither show as running forever nor block export.
fn reap(ctx: &Ctx, bundle: &Path) {
    ove_tools::tools::generate::reap(&mut *ctx.tools.borrow_mut(), bundle);
}

fn bundles(ctx: &Ctx) -> Vec<PathBuf> {
    ctx.lib.list().map(|v| v.iter().map(|l| l.bundle().to_path_buf()).collect()).unwrap_or_default()
}

pub fn run(ctx: &Ctx, cmd: &GenerateCmd) -> Out {
    match cmd {
        GenerateCmd::Image(a) => start(ctx, Kind::Image, a),
        GenerateCmd::Video(a) => start(ctx, Kind::Video, a),
        GenerateCmd::Voice(a) => start(ctx, Kind::Voice, a),
        GenerateCmd::Music(a) => start(ctx, Kind::Music, a),
        GenerateCmd::Sfx(a) => start(ctx, Kind::Sfx, a),
        GenerateCmd::Action(a) => action(ctx, a),
        GenerateCmd::Transition(a) => transition(ctx, a),
        GenerateCmd::Run { bundle, job } => {
            let j = run_job(ctx, bundle, job)?;
            Ok((job_json(&j), job_text(&j)))
        }
        GenerateCmd::Status { job, wait, cancel } => {
            let all = bundles(ctx);
            let (bundle, mut j) = ove_generate::job::find(all.iter().map(PathBuf::as_path), job)
                .ok_or_else(|| Fail::new("job.notFound", format!("no job {job} in the library")))?;
            if !j.status.done() {
                reap(ctx, &bundle);
                j = ove_generate::job::load(&bundle, &j.id).unwrap_or(j);
            }
            if *cancel && !j.status.done() {
                ove_generate::job::request_cancel(&bundle, &j.id)
                    .map_err(|e| Fail::new("file.unwritable", e.to_string()))?;
            }
            let deadline = std::time::Instant::now() + Duration::from_secs(1800);
            while (*wait || *cancel) && !j.status.done() && std::time::Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(500));
                // A worker that died leaves the job running forever: give it up.
                if j.status == Status::Running && now_ms() - j.updated_at > ove_generate::job::DEAD_WORKER_GRACE_MS {
                    reap(ctx, &bundle);
                }
                j = ove_generate::job::load(&bundle, &j.id).unwrap_or(j);
                if *cancel && !*wait {
                    break;
                }
            }
            Ok((job_json(&j), job_text(&j)))
        }
        GenerateCmd::List { project } => {
            let b = ctx.find(project)?;
            reap(ctx, &b);
            let jobs = ove_generate::job::list(&b);
            let text = if jobs.is_empty() {
                "no generation jobs".into()
            } else {
                jobs.iter().map(job_text).collect::<Vec<_>>().join("\n")
            };
            Ok((json!({"jobs": jobs}), text))
        }
        GenerateCmd::Models { kind, refresh } => {
            let refreshed = match (*refresh, ove_tools::session::config_dir()) {
                (true, Some(dir)) => Some(ove_generate::catalog::remote::refresh(&dir, now_ms(), true)),
                (true, None) => {
                    return Err(Fail::new("config.unavailable", "no configuration folder for the catalog settings"));
                }
                (false, _) => None,
            };
            let k = kind
                .as_deref()
                .map(|k| {
                    Kind::parse(k)
                        .ok_or_else(|| Fail::new("argument.invalid", "kind is image, video, voice, music or sfx"))
                })
                .transpose()?;
            let store = OsKeyStore;
            let ms: Vec<_> =
                ove_generate::catalog::models().into_iter().filter(|m| k.is_none_or(|k| m.kind == k)).collect();
            let text = ms
                .iter()
                .map(|m| {
                    format!(
                        "{}\t{}\t{}{}\t{}{}{}",
                        m.id,
                        m.kind.as_str(),
                        m.label,
                        if m.default { " (default)" } else { "" },
                        m.price.text(),
                        if m.actions.is_empty() { String::new() } else { format!("\t[{}]", m.actions.join(", ")) },
                        if store.get(m.provider).is_none() {
                            format!("\t(no {} key)", m.provider.label())
                        } else {
                            String::new()
                        }
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            let catalog = ove_generate::catalog::current();
            let head = refreshed.as_ref().map(|r| format!("{}\n", r.message)).unwrap_or_default();
            Ok((
                json!({"models": ms, "keys": ove_generate::keys::status(&store), "priceAsOf": catalog.price_as_of,
                       "refresh": refreshed}),
                format!(
                    "{head}{text}\nPrices are list prices as of {} to estimate cost; your provider bills you.",
                    catalog.price_as_of
                ),
            ))
        }
        GenerateCmd::Voices { search } => {
            let (key, _) = OsKeyStore
                .get(Provider::ElevenLabs)
                .ok_or_else(|| Fail::new("key.missing", "no ElevenLabs API key (`ove generate key set elevenlabs`)"))?;
            let v = ove_generate::providers::elevenlabs::voices(&key, search.as_deref())
                .map_err(|e| Fail::new(&e.code, e.message))?;
            let text = v
                .iter()
                .map(|x| format!("{}\t{}\t{}", x.id, x.name, x.category.as_deref().unwrap_or("")))
                .collect::<Vec<_>>()
                .join("\n");
            Ok((json!({"voices": v}), text))
        }
        GenerateCmd::Key { cmd } => {
            let store = OsKeyStore;
            match cmd {
                KeyCmd::Status => {
                    let s = ove_generate::keys::status(&store);
                    let text = s
                        .iter()
                        .map(|k| {
                            format!(
                                "{}\t{}",
                                k["label"].as_str().unwrap_or(""),
                                if k["hasKey"] == true {
                                    format!("set ({})", k["source"].as_str().unwrap_or(""))
                                } else {
                                    format!("not set — {}", k["keyUrl"].as_str().unwrap_or(""))
                                }
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    Ok((json!({"providers": s}), text))
                }
                KeyCmd::Set { provider: p } => {
                    let p = provider(p)?;
                    let mut key = String::new();
                    std::io::Read::read_to_string(&mut std::io::stdin(), &mut key)
                        .map_err(|e| Fail::new("stdin", e.to_string()))?;
                    store.set(p, &key).map_err(|e| Fail::new("key.invalid", e))?;
                    Ok((
                        json!({"provider": p.id(), "saved": true}),
                        format!("saved the {} key in the system credential store", p.label()),
                    ))
                }
                KeyCmd::Clear { provider: p } => {
                    let p = provider(p)?;
                    store.clear(p).map_err(|e| Fail::new("key.clear", e))?;
                    Ok((json!({"provider": p.id(), "cleared": true}), format!("removed the {} key", p.label())))
                }
            }
        }
    }
}
