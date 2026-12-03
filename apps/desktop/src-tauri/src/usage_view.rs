//! Settings → Activity and usage (add-workspace-modes-and-background-access D10, task 6.4): the open project's
//! revisions grouped by who made them (you, the assistant, an external agent by name, a template, a generation), and
//! the provider spend of its chats from the local cost ledger (the chats' turn results). It reads data on this
//! computer only and writes nothing.

use std::collections::BTreeMap;
use std::path::Path;

use ove_core::revision::{Actor, ActorKind, Source};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::AppState;
use crate::assistant::SpendView;
use crate::error::{AppError, AppResult, ErrorCode};
use crate::worker;

/// Revisions made by one kind of author.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ActivityGroup {
    /// `user`, `assistant`, `cli`, `mcp`, `template` or `generation`.
    pub kind: String,
    /// "You", "Assistant", the agent's client name, …
    pub name: String,
    pub revisions: u32,
    /// The latest of them, ms since the epoch.
    pub last_at: f64,
}

/// The spend of one chat.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChatSpendView {
    pub id: String,
    pub title: String,
    pub spend: SpendView,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ActivityUsageView {
    /// The open project's name; none: no project is open.
    pub project: Option<String>,
    pub groups: Vec<ActivityGroup>,
    pub chats: Vec<ChatSpendView>,
    /// Every chat of the project together.
    pub total: SpendView,
}

/// Who made a revision: its actor, else what its source says. Undo, redo and restore without an actor are the
/// person's; migrations are nobody's.
fn author(source: Source, actor: Option<&Actor>, summary: &str) -> Option<(String, String)> {
    if source == Source::Migration {
        return None;
    }
    if actor.is_none() && summary.starts_with("generate ") {
        return Some(("generation".into(), "Generation".into()));
    }
    let (key, name) = ove_tools::activity::actor_label(actor, source);
    let kind = key.split(':').next().unwrap_or("user").to_string();
    let kind = if kind == ActorKind::User.as_str() { "user".to_string() } else { kind };
    Some((kind, name))
}

/// Groups revisions by author, the most active first.
pub fn group_history(history: &[ove_store::project::HistoryEntry]) -> Vec<ActivityGroup> {
    let mut groups: BTreeMap<(String, String), ActivityGroup> = BTreeMap::new();
    for h in history {
        let Some((kind, name)) = author(h.source, h.actor.as_ref(), &h.summary) else { continue };
        let g = groups.entry((kind.clone(), name.clone())).or_insert(ActivityGroup {
            kind,
            name,
            revisions: 0,
            last_at: 0.0,
        });
        g.revisions += 1;
        g.last_at = g.last_at.max(h.time as f64);
    }
    let mut out: Vec<ActivityGroup> = groups.into_values().collect();
    out.sort_by(|a, b| b.revisions.cmp(&a.revisions).then(a.name.cmp(&b.name)));
    out
}

/// The spend of each chat of a bundle (newest first) and the total.
pub fn chat_spend(bundle: &Path) -> (Vec<ChatSpendView>, SpendView) {
    let store = ove_agent::chat::ChatStore::for_bundle(bundle);
    let chats = store
        .list()
        .into_iter()
        .map(|c| ChatSpendView { spend: store.spend(&c.id, 0).into(), id: c.id, title: c.title })
        .collect();
    (chats, store.project_spend(0).into())
}

/// The open project's activity and usage.
#[tauri::command]
#[specta::specta]
pub async fn activity_usage(app: AppHandle) -> AppResult<ActivityUsageView> {
    worker::blocking("activity_usage", move || {
        let state = app.state::<AppState>();
        let g = crate::projects::lock(&state.projects.open)?;
        let Some(p) = g.as_ref() else {
            return Ok(ActivityUsageView {
                project: None,
                groups: Vec::new(),
                chats: Vec::new(),
                total: SpendView::default(),
            });
        };
        let history = p.history().map_err(|e| AppError::new(ErrorCode::Io, e.to_string()))?;
        let (chats, total) = chat_spend(p.bundle());
        Ok(ActivityUsageView {
            project: Some(p.doc().project.name.clone()),
            groups: group_history(&history),
            chats,
            total,
        })
    })
    .await
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use ove_agent::chat::{ChatStore, Record};
    use ove_core::ops::Op;
    use serde_json::json;

    use super::*;

    fn result(cost: f64, input: u64) -> Record {
        Record::Result {
            is_error: false,
            duration_ms: 1,
            cost_usd: cost,
            text: String::new(),
            thread_usage: ove_agent::Usage { input_tokens: input, output_tokens: 3, ..Default::default() },
            time: 1,
            note: None,
            plan: None,
            api_key_env: None,
        }
    }

    #[test]
    fn revisions_group_by_author_and_spend_matches_the_turns() {
        let d = tempfile::tempdir().unwrap();
        let lib = ove_store::Library::open(d.path(), Arc::new(ove_core::SystemClock)).unwrap();
        let mut p = lib.create("Demo").unwrap();
        let rename = |n: &str| {
            let mut set = serde_json::Map::new();
            set.insert("name".into(), json!(n));
            vec![Op::UpdateProject { set, unset: vec![] }]
        };
        p.apply(rename("A"), Source::Gui, None).unwrap();
        p.apply(rename("B"), Source::Gui, None).unwrap();
        let mcp = Actor { kind: ActorKind::Mcp, client: Some("claude-code".into()), ..Default::default() };
        p.apply_as(rename("C"), Source::Mcp, None, Some(mcp.clone())).unwrap();
        p.apply_as(rename("D"), Source::Mcp, None, Some(mcp)).unwrap();
        p.apply_as(rename("E"), Source::Mcp, None, None).unwrap();
        p.apply(rename("F"), Source::Agent, None).unwrap();
        p.apply(rename("G"), Source::Gui, Some("generate image: a fox".into())).unwrap();
        let groups = group_history(&p.history().unwrap());
        let by = |kind: &str, name_has: &str| {
            groups.iter().find(|g| g.kind == kind && g.name.contains(name_has)).map(|g| g.revisions)
        };
        // The created project's first revision is the person's too.
        assert!(by("user", "You").unwrap() >= 2, "{groups:?}");
        assert_eq!(by("mcp", "Claude"), Some(2), "{groups:?}");
        assert_eq!(by("mcp", "MCP agent"), Some(1), "{groups:?}");
        assert_eq!(by("assistant", "Assistant"), Some(1), "{groups:?}");
        assert_eq!(by("generation", "Generation"), Some(1), "{groups:?}");

        // Spend: per chat and the total equal the turns' own costs.
        let store = ChatStore::for_bundle(p.bundle());
        let a = store.create("cut the intro", "m").unwrap();
        store.append(&a.id, &result(0.12, 100)).unwrap();
        store.append(&a.id, &result(0.08, 50)).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
        let b = store.create("add captions", "m").unwrap();
        store.append(&b.id, &result(0.30, 200)).unwrap();
        let (chats, total) = chat_spend(p.bundle());
        let cost = |title: &str| chats.iter().find(|c| c.title == title).map(|c| c.spend.cost_usd).unwrap();
        assert!((cost("cut the intro") - 0.20).abs() < 1e-9);
        assert!((cost("add captions") - 0.30).abs() < 1e-9);
        assert!((total.cost_usd - 0.50).abs() < 1e-9);
        assert_eq!((total.turns, total.input_tokens), (3.0, 350.0));
    }
}
