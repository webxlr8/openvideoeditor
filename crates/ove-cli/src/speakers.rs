//! `ove speakers …`: find who speaks in the project's media files and correct the result (registry tools
//! `identify_speakers`, `list_speakers`, `update_speaker`, `merge_speakers`, `split_speaker`).

use clap::Subcommand;
use serde_json::json;

use crate::common::{Ctx, Out};

#[derive(Subcommand)]
pub enum SpeakersCmd {
    /// Find who speaks when in media files (default every file with sound) and match them across files.
    Identify {
        /// Project name, id or bundle path.
        project: String,
        media: Vec<String>,
        /// How alike one file's stretches must sound to be one speaker, 0.2–0.9 (default 0.45).
        #[arg(long)]
        threshold: Option<f64>,
        /// How alike two files' speakers must sound to be one person, 0.2–0.9 (default 0.5).
        #[arg(long = "match")]
        match_threshold: Option<f64>,
        /// Identify again files that already have speakers.
        #[arg(long)]
        redo: bool,
    },
    /// The project's speakers with how long each speaks in each file.
    #[command(alias = "ls")]
    List {
        /// Project name, id or bundle path.
        project: String,
    },
    /// Rename a speaker.
    Rename {
        /// Project name, id or bundle path.
        project: String,
        id: String,
        name: String,
    },
    /// Change a speaker's colour (#rrggbb).
    Color {
        /// Project name, id or bundle path.
        project: String,
        id: String,
        color: String,
    },
    /// Merge speaker FROM into INTO (in one file with --media, else everywhere).
    Merge {
        /// Project name, id or bundle path.
        project: String,
        from: String,
        into: String,
        #[arg(long)]
        media: Option<String>,
    },
    /// Split a speaker in one media file in two.
    Split {
        /// Project name, id or bundle path.
        project: String,
        id: String,
        #[arg(long)]
        media: String,
        /// Name of the new speaker.
        #[arg(long)]
        name: Option<String>,
    },
}

pub fn run(ctx: &Ctx, cmd: &SpeakersCmd) -> Out {
    match cmd {
        SpeakersCmd::Identify { project, media, threshold, match_threshold, redo } => {
            let media = (!media.is_empty()).then_some(media);
            ctx.tool(
                "identify_speakers",
                json!({"project": project, "media": media, "threshold": threshold, "match": match_threshold, "redo": redo}),
            )
        }
        SpeakersCmd::List { project } => ctx.tool("list_speakers", json!({"project": project})),
        SpeakersCmd::Rename { project, id, name } => {
            ctx.tool("update_speaker", json!({"project": project, "id": id, "name": name}))
        }
        SpeakersCmd::Color { project, id, color } => {
            ctx.tool("update_speaker", json!({"project": project, "id": id, "color": color}))
        }
        SpeakersCmd::Merge { project, from, into, media } => {
            ctx.tool("merge_speakers", json!({"project": project, "from": from, "into": into, "media": media}))
        }
        SpeakersCmd::Split { project, id, media, name } => {
            ctx.tool("split_speaker", json!({"project": project, "id": id, "media": media, "name": name}))
        }
    }
}
