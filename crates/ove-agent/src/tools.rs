//! The assistant's tools: a thin adapter over the agent tool registry (`ove-tools`). The definitions are the
//! registry's in-app tools; inputs are validated against the registry's schemas; calls run on a [`ToolHost`] the
//! app implements. The project-level helpers here run the registry's handlers on a project the caller holds.

use ove_store::project::Project;
use ove_tools::spec::validate;
use ove_tools::tools::{code, media, timeline};
use ove_tools::{AppCtx, ProjectHost, Surface, ToolSpec};
use serde::Deserialize;
use serde_json::{Map, Value};

pub use ove_projection::textedit::TextEdit;

/// Where tools run. All results are text (usually JSON) handed back to the model; `Err` becomes an error result.
pub trait ToolHost: Send {
    fn print_timeline(&mut self, from: Option<usize>, lines: Option<usize>) -> Result<String, String>;
    fn apply_timeline(&mut self, req: ApplyRequest) -> Result<String, String>;
    fn verify_timeline(&mut self) -> Result<String, String>;
    fn list_media(&mut self) -> Result<String, String>;
    fn undo_last(&mut self) -> Result<String, String>;
    fn import_media(&mut self, _paths: Vec<String>) -> Result<String, String> {
        Err("Importing files is not available here; ask the user to import them.".into())
    }
    fn seek_viewer(&mut self, _seconds: f64) -> Result<String, String> {
        Err("The viewer is not available here.".into())
    }
    /// Shows a question card and blocks until the user answers (or the turn is stopped).
    fn ask_user(&mut self, question_id: &str, question: &str, options: &[String]) -> Result<String, String>;
    /// Checks a code item's composition (`codeComposition`). Hosts with a project resolve its aspect and assets.
    fn check_code(&mut self, composition: &Value, duration: f64) -> Result<String, String> {
        Ok(check_code(None, composition, duration))
    }
    /// Runs any registry tool with the full arguments (hosts over the app's open project run them through
    /// `ove_tools::AppCtx`). `None`: this host has no generic runner, so the tool's dedicated method above is used.
    fn run_tool(&mut self, _tool: &'static ToolSpec, _args: &Map<String, Value>) -> Option<Result<ToolOutput, String>> {
        None
    }
    /// A turn starts: the chat (the assistant's session) and turn its edits are recorded under.
    fn begin_turn(&mut self, _chat_id: &str, _turn_id: &str) {}
    /// Project revisions committed by tool calls since the last call (the turn records them so it can be reviewed
    /// and undone as a whole).
    fn take_revisions(&mut self) -> Vec<i64> {
        Vec::new()
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ApplyRequest {
    /// The `rev` the edits were made against (from the header of the printed timeline).
    #[serde(default)]
    pub rev: Option<i64>,
    #[serde(default)]
    pub edits: Option<Vec<TextEdit>>,
    /// A whole replacement projection instead of edits.
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub prefer: Option<String>,
}

impl ApplyRequest {
    /// The registry arguments for this request.
    pub fn args(&self) -> Map<String, Value> {
        let mut m = Map::new();
        if let Some(r) = self.rev {
            m.insert("rev".into(), r.into());
        }
        if let Some(e) = &self.edits {
            m.insert("edits".into(), serde_json::to_value(e).unwrap_or_default());
        }
        if let Some(s) = &self.source {
            m.insert("source".into(), s.clone().into());
        }
        if let Some(p) = &self.prefer {
            m.insert("prefer".into(), p.clone().into());
        }
        m
    }
}

/// A tool's result for the model: text, and images (frames, sheets) sent as image blocks.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ToolOutput {
    pub text: String,
    pub images: Vec<ove_tools::Png>,
}

impl From<String> for ToolOutput {
    fn from(text: String) -> ToolOutput {
        ToolOutput { text, images: Vec::new() }
    }
}

/// Most images one tool call sends to the model.
pub const MAX_IMAGES: usize = 12;

/// Tool definitions, in the registry's fixed order (the request prefix must stay byte-stable for prompt caching).
pub fn definitions() -> Vec<Value> {
    ove_tools::anthropic_list()
}

/// A short human label for a tool call, shown as a chip in the chat.
pub fn label(name: &str, input: &Value) -> String {
    let name = ove_tools::find(name).map(|t| t.name).unwrap_or(name);
    match name {
        "print_timeline" => "Reading the timeline".into(),
        "apply_timeline" => {
            let n = input["edits"].as_array().map(|a| a.len()).unwrap_or(0);
            if n > 0 {
                format!("Editing the timeline ({n} change{})", if n == 1 { "" } else { "s" })
            } else {
                "Rewriting the timeline".into()
            }
        }
        "verify_timeline" | "check_timeline" => "Checking the timeline".into(),
        "list_media" => "Looking at the media".into(),
        "undo_timeline" => "Undoing the last change".into(),
        "add_media" => "Importing media".into(),
        "seek" => match input["seconds"].as_f64() {
            Some(s) => format!("Jumping to {s:.1}s"),
            None => "Moving the playhead".into(),
        },
        "ask_user" => "Asking you".into(),
        "check_code" => "Checking motion graphics code".into(),
        "list_skills" => "Looking at the skills".into(),
        "read_skill" => match input["id"].as_str() {
            Some(id) => format!("Reading the {id} skill"),
            None => "Reading a skill".into(),
        },
        "manage_skills" => match input["action"].as_str() {
            Some("remove") => "Removing a skill".into(),
            Some("update") => "Updating a skill".into(),
            _ => "Saving a skill".into(),
        },
        "app_context" => "Looking at what you have open".into(),
        "docs" => "Reading the editing guide".into(),
        "look" => "Looking at the video".into(),
        "grab_frame" => "Looking at a frame".into(),
        "screenshot" => "Looking at the app".into(),
        "filmstrip" => "Looking through the video".into(),
        "layer_geometry" => "Measuring positions".into(),
        "inspect_color" => "Checking the colours".into(),
        "inspect_media" | "probe_media" => "Looking at a clip".into(),
        "waveform_image" => "Looking at the sound".into(),
        "audio_levels" => "Measuring the sound".into(),
        "measure_loudness" => "Measuring the loudness".into(),
        "edit_timeline" => "Editing the timeline".into(),
        "edit_keyframes" => "Editing keyframes".into(),
        "timeline_history" => "Looking at the history".into(),
        "undo_my_changes" => "Undoing its changes".into(),
        "add_marker" => "Adding a marker".into(),
        "update_marker" => "Changing a marker".into(),
        "remove_markers" => "Removing markers".into(),
        "list_markers" => "Looking at the markers".into(),
        "organize_media" => "Organising the media".into(),
        "search_media" => "Searching the media".into(),
        "relink_media" => "Finding missing media".into(),
        "remove_media" => "Removing media".into(),
        "extract_audio" => "Taking the sound out of a clip".into(),
        "save_range_as_media" => "Saving a range as media".into(),
        "transcribe_media" => "Transcribing".into(),
        "media_transcript" => "Reading a transcript".into(),
        "get_transcript" => "Reading the transcript".into(),
        "search_transcript" => "Searching the transcript".into(),
        "caption_from_transcript" => "Making captions".into(),
        "translate_captions" => "Translating captions".into(),
        "import_subtitles" => "Importing subtitles".into(),
        "export_subtitles" => "Exporting subtitles".into(),
        "find_fillers" => "Finding filler words".into(),
        "remove_words" => "Removing words".into(),
        "identify_speakers" => "Telling the speakers apart".into(),
        "list_speakers" => "Looking at the speakers".into(),
        "merge_speakers" => "Merging speakers".into(),
        "split_speaker" => "Splitting a speaker".into(),
        "update_speaker" => "Changing a speaker".into(),
        "detect_silence" => "Finding silences".into(),
        "remove_silence" => "Removing silences".into(),
        "detect_beats" => "Finding the beats".into(),
        "detect_scenes" => "Finding scene changes".into(),
        "duck_audio" => "Lowering music under speech".into(),
        "denoise_audio" => "Reducing noise".into(),
        "sync_items" => "Syncing clips".into(),
        "list_projects" => "Looking at the projects".into(),
        "show_project" => "Looking at the project".into(),
        "create_project" => "Creating a project".into(),
        "rename_project" => "Renaming the project".into(),
        "use_project" => "Opening a project".into(),
        "open_in_app" => "Opening it in the app".into(),
        "package_project" => "Packaging the project".into(),
        "list_timelines" => "Looking at the timelines".into(),
        "new_timeline" => "Adding a timeline".into(),
        "rename_timeline" => "Renaming a timeline".into(),
        "remove_timeline" => "Removing a timeline".into(),
        "nest_items" => "Nesting clips".into(),
        "flatten_nest" => "Unpacking a nest".into(),
        "create_multicam" => "Making a multicam group".into(),
        "show_multicam" => "Looking at the camera angles".into(),
        "switch_angle" => "Switching the camera angle".into(),
        "list_versions" => "Looking at the versions".into(),
        "save_version" => "Saving a version".into(),
        "print_version" => "Reading a version".into(),
        "diff_versions" => "Comparing versions".into(),
        "restore_version" => "Restoring a version".into(),
        "fork_version" => "Copying a version".into(),
        "port_version" => "Bringing changes over from a version".into(),
        "play" => "Playing".into(),
        "pause" => "Pausing".into(),
        "list_models" => "Looking at the AI models".into(),
        "list_models_local" => "Looking at the models on this computer".into(),
        "generate_image" => "Making an image".into(),
        "generate_video" => "Making a video".into(),
        "generate_music" => "Making music".into(),
        "generate_sfx" => "Making a sound effect".into(),
        "generate_voice" => "Making a voice".into(),
        "generate_transition" => "Making a transition".into(),
        "ai_clip_action" => "Changing a clip with AI".into(),
        "generation_status" => "Checking on the AI work".into(),
        "cancel_generation" => "Stopping the AI work".into(),
        "list_tasks" => "Looking at the tasks".into(),
        "wait_tasks" => "Waiting for tasks".into(),
        "cancel_task" => "Stopping a task".into(),
        "job_status" => "Checking an export".into(),
        "list_export_jobs" => "Looking at the exports".into(),
        "cancel_job" => "Stopping an export".into(),
        "export_video" => "Exporting the video".into(),
        "export_timeline_file" => "Exporting the timeline".into(),
        "import_timeline_file" => "Importing a timeline".into(),
        "send_feedback" => "Writing feedback".into(),
        other => other.to_string(),
    }
}

/// Validates a tool input against the registry and runs it on the host. `Err` is an error result for the model.
pub fn dispatch(host: &mut dyn ToolHost, tool_use_id: &str, name: &str, input: &Value) -> Result<String, String> {
    dispatch_full(host, tool_use_id, name, input).map(|o| o.text)
}

/// [`dispatch`] with the images the tool returned.
pub fn dispatch_full(
    host: &mut dyn ToolHost,
    tool_use_id: &str,
    name: &str,
    input: &Value,
) -> Result<ToolOutput, String> {
    let spec = ove_tools::find(name)
        .filter(|t| t.on(Surface::InApp))
        .ok_or_else(|| ove_tools::unknown(name, Surface::InApp).model_text())?;
    let args = input.as_object().ok_or("the input must be an object")?;
    validate(spec, args, Surface::InApp).map_err(|f| f.model_text())?;
    let a = ove_tools::Args(args);
    if spec.name == "ask_user" {
        let q = a.str("question").filter(|s| !s.trim().is_empty()).ok_or("`question` is required")?;
        let options: Vec<String> = a
            .value("options")
            .and_then(Value::as_array)
            .map(|o| o.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        return host.ask_user(tool_use_id, q, &options).map(ToolOutput::from);
    }
    if let Some(r) = host.run_tool(spec, args) {
        return r.map(|mut o| {
            o.images.truncate(MAX_IMAGES);
            o
        });
    }
    let positive = |k: &str| -> Result<Option<usize>, String> {
        match a.i64(k) {
            None => Ok(None),
            Some(n) if n >= 1 => Ok(Some(n as usize)),
            Some(_) => Err(format!("`{k}` must be a positive integer")),
        }
    };
    let r = match spec.name {
        "print_timeline" => host.print_timeline(positive("from")?, positive("lines")?),
        "apply_timeline" => {
            let req = ApplyRequest {
                rev: a.i64("rev"),
                edits: match a.value("edits") {
                    None => None,
                    Some(v) => Some(serde_json::from_value(v.clone()).map_err(|e| format!("invalid input: {e}"))?),
                },
                source: a.str("source").map(str::to_string),
                prefer: a.str("prefer").map(str::to_string),
            };
            if req.edits.is_none() == req.source.is_none() {
                return Err("give exactly one of `edits` or `source`".into());
            }
            host.apply_timeline(req)
        }
        "verify_timeline" => host.verify_timeline(),
        "list_media" => host.list_media(),
        "undo_timeline" => host.undo_last(),
        "add_media" => host.import_media(a.strings("paths")),
        "seek" => host.seek_viewer(a.f64("seconds").filter(|t| *t >= 0.0).ok_or("`seconds` must be ≥ 0")?),
        "check_code" => {
            let c = a.value("composition").filter(|c| c.is_object()).ok_or("`composition` must be an object")?;
            let d = match a.value("duration") {
                None => 4.0,
                Some(v) => {
                    v.as_f64().filter(|d| *d > 0.0 && d.is_finite()).ok_or("`duration` must be a positive number")?
                }
            };
            host.check_code(c, d)
        }
        other => Err(format!("`{other}` is not available here")),
    };
    r.map(ToolOutput::from)
}

/// Runs a registry tool on a project the caller holds, as the assistant: the model's text, or the refusal's.
pub fn run_on(p: &mut Project, name: &str, args: &Map<String, Value>) -> Result<String, String> {
    let spec = ove_tools::find(name).ok_or_else(|| format!("unknown tool `{name}`"))?;
    let mut host = ProjectHost { project: p };
    let mut ctx = AppCtx::assistant(&mut host);
    ove_tools::call(&mut ctx, name, args).map(|r| spec.model_text(&r)).map_err(|f| f.model_text())
}

// ------------------------------------------------------------------------------------------------------------------
// The registry's handlers over an open project

/// `print_timeline`.
pub fn print(p: &Project, from: Option<usize>, lines: Option<usize>) -> String {
    timeline::print_model(&timeline::print_receipt(p, from, lines))
}

/// `apply_timeline`: plans the edit with the 3-way merge and applies it as one agent revision.
pub fn apply(p: &mut Project, req: ApplyRequest) -> Result<String, String> {
    run_on(p, "apply_timeline", &req.args())
}

/// `verify_timeline`.
pub fn verify(p: &Project) -> String {
    match timeline::verify_receipt(p) {
        Ok(r) => r.text,
        Err(f) => f.message,
    }
}

/// `list_media`.
pub fn list_media(p: &Project) -> String {
    media::list_receipt(p, false).json.to_string()
}

/// `check_code`: the motion-graphics check as compact JSON. With a project, the frame size follows its aspect ratio
/// and image assets (media ids or names) load from its media.
pub fn check_code(p: Option<&Project>, composition: &Value, duration: f64) -> String {
    code::check(p, composition, duration).to_string()
}

/// `undo_timeline` (formerly `undo_last`): reverts the latest revision if it was the assistant's.
pub fn undo_last(p: &mut Project) -> Result<String, String> {
    run_on(p, "undo_timeline", &Map::new())
}

#[cfg(test)]
mod label_tests {
    use super::*;

    #[test]
    fn every_tool_the_chat_runs_reads_as_words() {
        for t in ove_tools::TOOLS.iter().filter(|t| t.on(Surface::InApp) || ove_tools::in_chat(t)) {
            let l = label(t.name, &serde_json::json!({}));
            assert!(l != t.name && !l.contains('_') && !l.contains("  "), "{} shows as {l:?}", t.name);
        }
        assert_eq!(label("seek", &serde_json::json!({"seconds": 1.5})), "Jumping to 1.5s");
        assert_eq!(label("read_skill", &serde_json::json!({"id": "captions"})), "Reading the captions skill");
    }
}
