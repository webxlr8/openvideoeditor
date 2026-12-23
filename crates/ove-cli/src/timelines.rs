//! `ove timeline …`: list, add, rename and remove timelines, nest items and flatten a nest (registry tools
//! `list_timelines`, `new_timeline`, `rename_timeline`, `remove_timeline`, `nest_items`, `flatten_nest`). Edit a
//! timeline's content with `ove source print|apply --timeline <id>`.

use clap::Subcommand;
use serde_json::json;

use crate::common::{Ctx, Out};

#[derive(Subcommand)]
pub enum TimelineCmd {
    /// List timelines: id, name, kind, aspect, frame rate, duration, projection file and the nests that use them.
    #[command(alias = "ls")]
    List {
        /// Project name, id or bundle path.
        project: String,
    },
    /// Add an empty timeline.
    New {
        /// Project name, id or bundle path.
        project: String,
        name: String,
        /// 16:9, 4:3, 3:4, 9:16, 1:1 or 4:5 (default the project's).
        #[arg(long)]
        aspect: Option<String>,
        /// Frame rate (default the project's).
        #[arg(long)]
        fps: Option<f64>,
    },
    /// Rename a timeline.
    Rename {
        /// Project name, id or bundle path.
        project: String,
        timeline: String,
        name: String,
    },
    /// Remove a timeline with its tracks and items (refused while a nest or multicam item uses it).
    #[command(alias = "remove")]
    Rm {
        /// Project name, id or bundle path.
        project: String,
        timeline: String,
    },
    /// Move items into a new timeline and put one nest item in their place (item ids are kept).
    Nest {
        /// Project name, id or bundle path.
        project: String,
        #[arg(required = true)]
        items: Vec<String>,
        /// Name of the new timeline.
        #[arg(long)]
        name: Option<String>,
    },
    /// Put a nest's items back in place of the nest item.
    Flatten {
        /// Project name, id or bundle path.
        project: String,
        item: String,
    },
}

pub fn run(ctx: &Ctx, cmd: &TimelineCmd) -> Out {
    match cmd {
        TimelineCmd::List { project } => ctx.tool("list_timelines", json!({"project": project})),
        TimelineCmd::New { project, name, aspect, fps } => {
            ctx.tool("new_timeline", json!({"project": project, "name": name, "aspect": aspect, "fps": fps}))
        }
        TimelineCmd::Rename { project, timeline, name } => {
            ctx.tool("rename_timeline", json!({"project": project, "timeline": timeline, "name": name}))
        }
        TimelineCmd::Rm { project, timeline } => {
            ctx.tool("remove_timeline", json!({"project": project, "timeline": timeline}))
        }
        TimelineCmd::Nest { project, items, name } => {
            ctx.tool("nest_items", json!({"project": project, "items": items, "name": name}))
        }
        TimelineCmd::Flatten { project, item } => ctx.tool("flatten_nest", json!({"project": project, "item": item})),
    }
}
