//! Which integrations a chat session gets (design D8, "Security review" 9 and 12): the tool servers of installed,
//! turned-on, unrevoked integrations whose secrets are set, each started through `ove integrations serve`, and the
//! allowlist that keeps their tools behind the person's answer.

use std::collections::BTreeSet;
use std::path::Path;

use ove_agents::acp::{IntegrationAllow, McpServer};

use super::secrets::{SecretStore, status};
use super::serve::serve_command;
use super::{IntegrationStore, apply_revocations, fetch_registry};
use crate::skills::catalog::Fetch;

/// The integration servers for a session, their allowlist entries, and what the person should be told.
#[derive(Debug, Default)]
pub struct ChatServers {
    pub servers: Vec<McpServer>,
    pub allow: Vec<IntegrationAllow>,
    pub notices: Vec<String>,
}

/// Most characters of an id in a server name: agents cap a tool's whole name (`mcp__<server>__<tool>`) near 64.
const NAME_ID_CHARS: usize = 24;

fn runnable(store: &IntegrationStore) -> Vec<super::Installed> {
    store.list().into_iter().filter(|i| i.enabled && i.revoked.is_none() && i.server_bin.is_some()).collect()
}

/// Before integration servers start: reads the revoked list of every registry an integration that would start came
/// from, and turns off what it revokes. Returns notices for the person (what was turned off, or that the check could
/// not be made; the chat still starts).
pub fn check_revocations(store: &IntegrationStore, net: &dyn Fetch) -> Vec<String> {
    let registries: BTreeSet<String> = runnable(store).into_iter().map(|i| i.registry).collect();
    let mut notices = Vec::new();
    for url in registries {
        match fetch_registry(&url, net) {
            Ok(reg) => {
                for (id, why) in apply_revocations(store, &reg) {
                    let name = store.get(&id).map(|i| i.manifest.name).unwrap_or(id);
                    notices.push(format!("{name} was turned off: its registry revoked it ({why})."));
                }
            }
            Err(e) => {
                tracing::warn!(registry = %url, error = %e.message, "could not read the revoked list");
                notices.push(
                    "The integrations registry could not be reached to check for revoked integrations; they start \
                     anyway."
                        .into(),
                );
            }
        }
    }
    notices
}

/// The servers a chat session gets. `ove` is the app's command-line program; `suffix` makes each server name unique
/// to the session (8 hex characters).
pub fn chat_servers(
    store: &IntegrationStore,
    secrets: &dyn SecretStore,
    ove: &Path,
    suffix: &mut dyn FnMut() -> String,
) -> ChatServers {
    let mut out = ChatServers::default();
    for i in runnable(store) {
        let m = &i.manifest;
        let Some(server) = &m.server else { continue };
        let envs: Vec<String> = m.secrets.iter().map(|s| s.env.clone()).collect();
        let missing: Vec<String> = status(secrets, &m.id, &envs)
            .into_iter()
            .filter(|(_, set)| !set)
            .filter_map(|(env, _)| m.secrets.iter().find(|s| s.env == env).map(|s| s.label.clone()))
            .collect();
        if !missing.is_empty() {
            out.notices.push(format!(
                "{} is not in this chat: it needs its {} (Settings → Integrations).",
                m.name,
                missing.join(", ")
            ));
            continue;
        }
        let short: String = m.id.chars().take(NAME_ID_CHARS).collect();
        let name = format!("ove-int-{}-{}", short.trim_end_matches('-'), suffix());
        let (command, args) = serve_command(ove, &m.id);
        out.servers.push(McpServer { name: name.clone(), command, args });
        out.allow.push(IntegrationAllow {
            server: name,
            id: m.id.clone(),
            name: m.name.clone(),
            tools: server.tools.clone(),
            asks_always: server.asks_always.clone(),
            // Only a reviewed integration can skip the question (also refused when the switch is set).
            dont_ask: i.dont_ask && i.reviewed,
            reviewed: i.reviewed,
            hosts: m.permissions.as_ref().map(|p| p.network.clone()).unwrap_or_default(),
        });
    }
    out
}

/// Whether the chat's `add_media` may import `path` (design D6 and "Security review" 5): a plain file, not a symbolic
/// link and with no other hard link, whose canonical path is inside an installed integration's output folder. The
/// media probe `add_media` runs is the last check. Returns the canonical path.
pub fn chat_import_allowed(store: &IntegrationStore, path: &str) -> Result<std::path::PathBuf, crate::fail::Fail> {
    use crate::fail::Fail;
    let refuse = |why: &str| {
        Fail::new(
            "tool.unavailable",
            format!(
                "{path}: {why}; in the app's chat, only an integration's results can be imported (the person imports other files in the app)"
            ),
        )
    };
    let meta = std::fs::symlink_metadata(path).map_err(|_| refuse("there is no such file"))?;
    if meta.file_type().is_symlink() {
        return Err(refuse("it is a symbolic link"));
    }
    if !meta.is_file() {
        return Err(refuse("it is not a file"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 {
            return Err(refuse("it has another hard link"));
        }
    }
    let canonical = dunce::canonicalize(path).map_err(|_| refuse("there is no such file"))?;
    let inside = store.list().iter().any(|i| {
        dunce::canonicalize(store.out_dir(&i.manifest.id))
            .is_ok_and(|out| canonical.starts_with(&out) && canonical != out)
    });
    if inside { Ok(canonical) } else { Err(refuse("it is not in an installed integration's output folder")) }
}
