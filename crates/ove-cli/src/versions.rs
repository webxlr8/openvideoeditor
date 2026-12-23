//! `ove version …`: save, list, print, diff and restore named versions (registry tools `save_version`,
//! `list_versions`, `print_version`, `diff_versions`, `restore_version`).

use clap::Subcommand;
use serde_json::json;

use crate::common::{Ctx, Out};

#[derive(Subcommand)]
pub enum VersionCmd {
    /// Save the current revision as a named version.
    Save {
        /// Project name, id or bundle path.
        project: String,
        name: String,
        #[arg(long)]
        note: Option<String>,
    },
    /// List named versions, oldest first.
    #[command(alias = "ls")]
    List {
        /// Project name, id or bundle path.
        project: String,
    },
    /// Print a version's timeline projection.
    Print {
        /// Project name, id or bundle path.
        project: String,
        name: String,
        #[arg(long)]
        from: Option<i64>,
        #[arg(long)]
        lines: Option<i64>,
    },
    /// Compare two versions, or a version and the current timeline: added, removed, moved, trimmed, changed.
    Diff {
        /// Project name, id or bundle path.
        project: String,
        from: String,
        to: Option<String>,
    },
    /// Make the timeline equal to a version again (one undoable revision).
    Restore {
        /// Project name, id or bundle path.
        project: String,
        name: String,
    },
    /// Fork a version into a new timeline (--as-timeline), to edit it beside the current cut.
    Fork {
        /// Project name, id or bundle path.
        project: String,
        name: String,
        /// Fork into a timeline of the project (the only kind of fork).
        #[arg(long = "as-timeline", required = true)]
        as_timeline: bool,
        /// Name of the new timeline (default: the version name).
        #[arg(long)]
        title: Option<String>,
        /// Timeline of the version to fork (default the main timeline).
        #[arg(long)]
        source: Option<String>,
    },
    /// Port a fork's changes back onto the timeline it came from, with the three-way merge.
    Port {
        /// Project name, id or bundle path.
        project: String,
        /// The fork's timeline id.
        timeline: String,
        /// Which side wins a conflict: file (the fork, default) or editor (the source).
        #[arg(long)]
        prefer: Option<String>,
    },
}

pub fn run(ctx: &Ctx, cmd: &VersionCmd) -> Out {
    match cmd {
        VersionCmd::Fork { project, name, title, source, .. } => {
            ctx.tool("fork_version", json!({"project": project, "name": name, "title": title, "source": source}))
        }
        VersionCmd::Port { project, timeline, prefer } => {
            ctx.tool("port_version", json!({"project": project, "timeline": timeline, "prefer": prefer}))
        }
        VersionCmd::Save { project, name, note } => {
            ctx.tool("save_version", json!({"project": project, "name": name, "note": note}))
        }
        VersionCmd::List { project } => ctx.tool("list_versions", json!({"project": project})),
        VersionCmd::Print { project, name, from, lines } => {
            ctx.tool("print_version", json!({"project": project, "name": name, "from": from, "lines": lines}))
        }
        VersionCmd::Diff { project, from, to } => {
            ctx.tool("diff_versions", json!({"project": project, "from": from, "to": to}))
        }
        VersionCmd::Restore { project, name } => ctx.tool("restore_version", json!({"project": project, "name": name})),
    }
}
