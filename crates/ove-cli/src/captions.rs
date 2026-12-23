//! `ove captions …`: subtitle files and translation (registry tools `import_subtitles`, `export_subtitles`,
//! `translate_captions`). Building captions from the transcript is `ove audio captions`.

use std::path::PathBuf;

use clap::Subcommand;
use serde_json::json;

use crate::common::{Ctx, Out};

#[derive(Subcommand)]
pub enum CaptionsCmd {
    /// Import an SRT or WebVTT file as caption items on a new caption track.
    Import {
        /// Project name, id or bundle path.
        project: String,
        file: PathBuf,
        /// Name of the new caption track (default the file name).
        #[arg(long)]
        name: Option<String>,
        /// Seconds added to every cue.
        #[arg(long, allow_negative_numbers = true)]
        offset: Option<f64>,
        /// Caption style id.
        #[arg(long)]
        preset: Option<String>,
    },
    /// Write a caption track as SRT or WebVTT (format from the extension or --format).
    Export {
        /// Project name, id or bundle path.
        project: String,
        out: PathBuf,
        #[arg(long)]
        format: Option<String>,
        /// Caption track id or name (default the first with captions).
        #[arg(long)]
        track: Option<String>,
        /// WebVTT word timestamps.
        #[arg(long)]
        words: bool,
    },
    /// Translate a caption track into a new caption track through the connected agent.
    Translate {
        /// Project name, id or bundle path.
        project: String,
        /// Target language (ISO 639-1, for example es).
        language: String,
        /// Caption track id or name (default the first with captions).
        #[arg(long)]
        track: Option<String>,
        /// A JSON file holding the translations: {"<caption id>": "<text>", …} (instead of asking an agent).
        #[arg(long)]
        from: Option<PathBuf>,
    },
}

pub fn run(ctx: &Ctx, cmd: &CaptionsCmd) -> Out {
    match cmd {
        CaptionsCmd::Import { project, file, name, offset, preset } => ctx.tool(
            "import_subtitles",
            json!({"project": project, "file": file, "trackName": name, "offset": offset, "preset": preset}),
        ),
        CaptionsCmd::Export { project, out, format, track, words } => ctx.tool(
            "export_subtitles",
            json!({"project": project, "out": out, "format": format, "track": track, "wordTimestamps": words}),
        ),
        CaptionsCmd::Translate { project, language, track, from } => {
            let translations = match from {
                Some(p) => {
                    let text = std::fs::read_to_string(p).map_err(|e| {
                        crate::common::Fail::new("file.unreadable", format!("could not read {}: {e}", p.display()))
                    })?;
                    Some(serde_json::from_str::<serde_json::Value>(&text).map_err(|e| {
                        crate::common::Fail::new("argument.invalid", format!("{} is not JSON: {e}", p.display()))
                    })?)
                }
                None => None,
            };
            ctx.tool(
                "translate_captions",
                json!({"project": project, "language": language, "track": track, "translations": translations}),
            )
        }
    }
}
