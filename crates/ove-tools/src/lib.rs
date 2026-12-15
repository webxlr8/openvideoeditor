//! The agent tool registry (change unify-agent-tool-layer, design D1): every tool an agent can call is described
//! once — name, description, input schema, annotations and the surfaces it appears on — and has one handler. The
//! in-app assistant, `ove mcp` and the pinned server list and call tools through this crate, and the `ove` command
//! line calls the same handlers, so the surfaces cannot drift apart.
//!
//! A handler sees only a [`ToolCtx`]: [`BundleCtx`] (projects on disk), [`LinkCtx`] (on disk, through the running
//! app when it holds the project) or [`AppCtx`] (the project open in the desktop app).
#![forbid(unsafe_code)]

pub mod activity;
pub mod app;
pub mod bundle;
pub mod ctx;
pub mod edits;
pub mod fail;
pub mod integrations;
pub mod receipt;
pub mod registry;
pub mod session;
pub mod skills;
pub mod spec;
pub mod tools;

use serde_json::{Map, Value, json};

pub use app::{AppCtx, AppHost, ProjectHost};
pub use bundle::{Binding, BundleCtx, LinkCtx, ProgressStyle};
pub use ctx::{Editor, Surface, ToolCtx};
pub use fail::Fail;
pub use receipt::{Png, Receipt};
pub use registry::TOOLS;
pub use session::Session;
pub use spec::{Args, ToolSpec};

/// A tool by name or former name.
pub fn find(name: &str) -> Option<&'static ToolSpec> {
    TOOLS.iter().find(|t| t.name == name).or_else(|| TOOLS.iter().find(|t| t.aliases.contains(&name)))
}

/// The tools that appear on a surface, in registry order.
pub fn tools_on(surface: Surface) -> impl Iterator<Item = &'static ToolSpec> {
    TOOLS.iter().filter(move |t| t.on(surface))
}

/// Pinned tools the app's chat does not offer an installed agent (add-local-agents-and-onboarding design D6 layer
/// 3): they read or write files by path outside the project's revisions (importing, relinking, exporting,
/// interchange files, saving a range as a file), write to the project without going through the app (saving a
/// named version), open other projects in the app, send data elsewhere, or stop the person's own jobs. The person does these in the app. Tools that spend money are left out too ([`in_chat`]).
///
/// `add_media` is offered, limited to the results of installed integrations ([`CHAT_LIMITED`]).
pub const NOT_IN_CHAT: &[&str] = &[
    "relink_media",
    "export_video",
    "export_timeline_file",
    "import_timeline_file",
    "save_range_as_media",
    "save_version",
    "open_in_app",
    "use_project",
    "send_feedback",
    "cancel_job",
    "cancel_task",
    "cancel_generation",
];

/// Tools the app's chat offers with limits its session checks (add-integrations-marketplace D6): `add_media` imports
/// only files in an installed integration's output folder (`integrations::chat::chat_import_allowed`).
pub const CHAT_LIMITED: &[&str] = &["add_media"];

/// True when the app's chat offers `t` to an installed agent: a pinned tool that spends nothing and is not in
/// [`NOT_IN_CHAT`]. `ove mcp --project … --turn <chat turn>` offers only these, and the chat grants an agent's
/// permission requests only for these.
pub fn in_chat(t: &ToolSpec) -> bool {
    t.on(Surface::Pinned) && !t.annotations.spends && !NOT_IN_CHAT.contains(&t.name)
}

fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cur = row[j + 1];
            row[j + 1] = (prev + usize::from(ca != *cb)).min(row[j] + 1).min(cur + 1);
            prev = cur;
        }
    }
    row[b.len()]
}

/// Up to three tool names on `surface` closest to `name` (shared words count, then edit distance).
pub fn suggest(name: &str, surface: Surface) -> Vec<&'static str> {
    let words: Vec<&str> = name.split('_').filter(|w| !w.is_empty()).collect();
    // Ties go to the smaller edit distance, then the name.
    let mut scored: Vec<(usize, usize, &'static str)> = tools_on(surface)
        .map(|t| {
            let shared = t.name.split('_').filter(|w| words.contains(w)).count();
            let d = distance(name, t.name);
            (d.saturating_sub(shared * 4), d, t.name)
        })
        .collect();
    scored.sort();
    scored.into_iter().take(3).map(|(_, _, n)| n).collect()
}

/// The refusal for a tool name that does not exist on `surface`.
pub fn unknown(name: &str, surface: Surface) -> Fail {
    let close = suggest(name, surface);
    Fail::new("tool.unknown", format!("there is no tool `{name}`; closest: {}", close.join(", ")))
        .details(json!({"suggestions": close}))
}

/// Validates the arguments and runs a tool.
pub fn call(ctx: &mut dyn ToolCtx, name: &str, args: &Map<String, Value>) -> Result<Receipt, Fail> {
    let surface = ctx.surface();
    let t = find(name).filter(|t| t.on(surface)).ok_or_else(|| unknown(name, surface))?;
    // Reads of the timeline are shown live in the running app (design D5 of add-agent-chat-context-and-activity).
    let valid = spec::validate(t, args, surface);
    let watched = activity::watched(t.name) && valid.is_ok();
    let bundle = if watched { ctx.bundle(args.get("project").and_then(Value::as_str)).ok() } else { None };
    if let (Some(b), Some(a)) = (&bundle, activity::before(t.name, args)) {
        ctx.notify(b, &a);
    }
    let r = valid.and_then(|()| (t.run)(ctx, &Args(args)));
    if let (Some(b), Ok(receipt)) = (&bundle, &r)
        && let Some(a) = activity::after(t.name, args, receipt)
    {
        ctx.notify(b, &a);
    }
    // The session remembers what ran (feedback reports list it).
    if let Some(s) = ctx.session() {
        s.note_call(t.name, r.as_ref().err().map(|f| f.code.as_str()));
    }
    r
}

/// The MCP `tools/list` entries for a surface.
pub fn mcp_list(surface: Surface) -> Value {
    mcp_list_of(tools_on(surface))
}

/// The MCP `tools/list` entries for these tools.
pub fn mcp_list_of(tools: impl Iterator<Item = &'static ToolSpec>) -> Value {
    let tools: Vec<Value> = tools
        .map(|t| {
            json!({
                "name": t.name,
                "description": t.about,
                "inputSchema": t.schema(),
                "annotations": {
                    "readOnlyHint": t.annotations.read_only,
                    "destructiveHint": t.annotations.destructive,
                    "openWorldHint": t.annotations.spends,
                },
            })
        })
        .collect();
    json!({"tools": tools})
}

/// The in-app assistant's tool definitions (Messages API shape), in registry order. Inputs stream as they are
/// generated and are validated here before running.
pub fn anthropic_list() -> Vec<Value> {
    tools_on(Surface::InApp)
        .map(|t| {
            json!({
                "name": t.name,
                "description": t.about,
                "input_schema": t.schema(),
                "eager_input_streaming": true,
            })
        })
        .collect()
}

/// The tool table of docs/cli/tools.md (kept in step with the registry by a test).
pub fn docs_table() -> String {
    let mut s = String::from("| Tool | Former names | Surfaces | Kind | Arguments |\n|---|---|---|---|---|\n");
    for t in TOOLS {
        let mut on = Vec::new();
        for (bit, name) in [(spec::IN_APP, "in-app"), (spec::MCP, "mcp"), (spec::PINNED, "pinned")] {
            if t.surfaces & bit != 0 {
                on.push(name);
            }
        }
        let a = t.annotations;
        let kind = match (a.read_only, a.destructive, a.spends, a.needs_app) {
            (_, _, true, _) => "spends",
            (_, true, _, _) => "destructive",
            (true, _, _, true) => "read, app",
            (true, ..) => "read",
            (false, _, _, true) => "write, app",
            _ => "write",
        };
        let args: Vec<String> = t
            .args
            .iter()
            .filter(|x| !x.cli_only)
            .map(|x| if x.required { format!("`{}`", x.name) } else { format!("`{}`?", x.name) })
            .collect();
        s.push_str(&format!(
            "| `{}` | {} | {} | {} | {} |\n",
            t.name,
            t.aliases.iter().map(|x| format!("`{x}`")).collect::<Vec<_>>().join(", "),
            on.join(", "),
            kind,
            args.join(" ")
        ));
    }
    s
}
