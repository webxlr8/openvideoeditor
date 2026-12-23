//! `ove multicam …`: make a multicam group, switch angles and show the program cut (registry tools
//! `create_multicam`, `switch_angle`, `show_multicam`).

use clap::Subcommand;
use serde_json::json;

use crate::common::{Ctx, Out};

#[derive(Subcommand)]
pub enum MulticamCmd {
    /// Make a group from camera and microphone files (the first is the sync reference), synced by sound.
    Create {
        /// Project name, id or bundle path.
        project: String,
        #[arg(required = true, num_args = 2..)]
        media: Vec<String>,
        #[arg(long)]
        name: Option<String>,
        /// Do not add a program item to the main timeline.
        #[arg(long)]
        no_program: bool,
        /// Do not sync the members (keep them at 0).
        #[arg(long)]
        no_sync: bool,
    },
    /// Switch program items to an angle (track id, label or number) or audio members over a range.
    Switch {
        /// Project name, id or bundle path.
        project: String,
        /// Angle member: track id, label or number (1, 2, …).
        angle: Option<String>,
        /// Start of the range, seconds.
        #[arg(long)]
        from: f64,
        /// End of the range, seconds (default: the end of the program item at --from).
        #[arg(long)]
        to: Option<f64>,
        /// Audio members, comma-separated.
        #[arg(long, value_delimiter = ',')]
        audio: Option<Vec<String>>,
        /// Timeline holding the program items (default the main timeline).
        #[arg(long)]
        timeline: Option<String>,
    },
    /// The program cut: ranges with their angle and audio members, and the groups.
    Show {
        /// Project name, id or bundle path.
        project: String,
        #[arg(long)]
        timeline: Option<String>,
    },
}

pub fn run(ctx: &Ctx, cmd: &MulticamCmd) -> Out {
    match cmd {
        MulticamCmd::Create { project, media, name, no_program, no_sync } => ctx.tool(
            "create_multicam",
            json!({"project": project, "media": media, "name": name, "program": !no_program, "sync": !no_sync}),
        ),
        MulticamCmd::Switch { project, angle, from, to, audio, timeline } => ctx.tool(
            "switch_angle",
            json!({"project": project, "angle": angle, "from": from, "to": to, "audio": audio, "timeline": timeline}),
        ),
        MulticamCmd::Show { project, timeline } => {
            ctx.tool("show_multicam", json!({"project": project, "timeline": timeline}))
        }
    }
}
