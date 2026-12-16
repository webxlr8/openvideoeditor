//! `ove integrations …` (add-integrations-marketplace task 4.3): list, show, install, update, remove, off, on, a
//! secret, and `serve` (how every integration's tool server starts). Install and update show the details and need
//! `--yes` with the manifest hash that was shown; agents get no tool to install.

use std::io::Read;

use clap::Subcommand;
use ove_tools::integrations::secrets::{Keychain, SecretStore};
use ove_tools::integrations::{self as integ, IntegrationStore, Net, Registry};
use ove_tools::skills::SkillStore;
use serde_json::{Value, json};

use crate::common::{Fail, Out};

#[derive(Subcommand)]
pub enum IntegrationsCmd {
    /// The registry's integrations and the installed ones.
    List {
        /// A registry address instead of the configured one (https, http to this computer, or file://).
        #[arg(long)]
        registry: Option<String>,
    },
    /// An integration's details: publisher, permissions, tools, skills, secrets, and how its server starts.
    Show {
        id: String,
        #[arg(long)]
        registry: Option<String>,
    },
    /// Install an integration. Without --yes the details are printed with the command that confirms them.
    Install {
        id: String,
        /// Confirm, after reading the details.
        #[arg(long)]
        yes: bool,
        /// The manifest hash the details showed (install refuses a registry that changed since).
        #[arg(long)]
        sha256: Option<String>,
        /// Install the skills only, when the tool server cannot run here.
        #[arg(long)]
        skills_only: bool,
        #[arg(long)]
        registry: Option<String>,
    },
    /// Install the registry's newer version (shows what changed in permissions, secrets and tools first).
    Update {
        id: String,
        #[arg(long)]
        yes: bool,
        #[arg(long)]
        sha256: Option<String>,
        #[arg(long)]
        skills_only: bool,
        #[arg(long)]
        registry: Option<String>,
    },
    /// Remove an integration: its files, secrets and the skills it installed that were not edited.
    Remove { id: String },
    /// Turn an integration off: chats stop getting its tools and its skills.
    Off { id: String },
    /// Turn an integration on again.
    On { id: String },
    /// Store a secret the integration declares, read from standard input (never from the command line).
    Secret { id: String, env: String },
    /// Start an integration's tool server (MCP on standard input and output). Agents' configurations run this.
    Serve { id: String },
    /// The registry address in use; `--set <address>` changes it (empty: the public registry). Fetches nothing.
    Registry {
        #[arg(long)]
        set: Option<String>,
    },
    /// Add an integration's tools to an agent (claude, codex or cursor). Its configuration runs
    /// `ove integrations serve <id>` and holds no secret.
    Connect {
        id: String,
        #[arg(long)]
        agent: String,
    },
    /// Remove an integration's tools from an agent (claude, codex or cursor).
    Disconnect {
        id: String,
        #[arg(long)]
        agent: String,
    },
}

fn known_agent(agent: &str) -> Result<(), Fail> {
    if ove_agents::integrations::AGENTS.contains(&agent) {
        Ok(())
    } else {
        Err(Fail::new(
            "argument.invalid",
            format!("--agent must be one of {}", ove_agents::integrations::AGENTS.join(", ")),
        ))
    }
}

fn store() -> Result<IntegrationStore, Fail> {
    IntegrationStore::shared()
        .ok_or_else(|| Fail::new("integrations.config", "could not find the app's configuration folder"))
}

fn skills_store() -> Result<SkillStore, Fail> {
    let lib = ove_store::library::resolve_library(None).map_err(|e| Fail::new("library", e.to_string()))?;
    Ok(SkillStore::of_library(&lib))
}

/// The address `ove` reads: `--registry`, else `OVE_INTEGRATIONS_REGISTRY`, the setting (with the skills catalog's
/// address copied in once), `OVE_SKILLS_CATALOG`, the public registry.
fn registry_address(addr: &Option<String>) -> String {
    if let Some(a) = addr.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
        return a.to_string();
    }
    let setting = ove_tools::session::config_dir()
        .and_then(|c| integ::settings::registry_setting(&c, skills_store().ok().as_ref()));
    integ::registry_url(setting.as_deref())
}

fn registry(addr: &Option<String>) -> Result<Registry, Fail> {
    integ::fetch_registry(&registry_address(addr), &Net)
}

fn conv(f: ove_tools::fail::Fail) -> Fail {
    Fail::new(f.code, f.message).details(f.details)
}

fn details(e: &integ::Entry, node: bool) -> (Value, String) {
    let m = &e.manifest;
    let perms = m.permissions.clone().unwrap_or(integ::Permissions { network: vec![], files: "none".into() });
    let server = m.server.as_ref().map(|s| match (&s.node, s.download.get(integ::this_platform())) {
        (Some(n), _) => format!(
            "Node.js package {}@{} (needs Node.js{})",
            n.package,
            n.version,
            if node { "" } else { ", not found here" }
        ),
        (None, Some(d)) => format!("a signed download for {} ({})", integ::this_platform(), d.url),
        (None, None) => format!("no download for {}", integ::this_platform()),
    });
    let mut t = vec![
        format!(
            "{} {} by {}{}",
            m.name,
            m.version,
            m.publisher.name,
            if e.reviewed { " (reviewed)" } else { " (NOT reviewed)" }
        ),
        m.description.clone(),
        format!("licence {} · {}", m.licence, m.homepage),
    ];
    if !m.skills.is_empty() {
        t.push(format!("skills: {}", m.skills.join(", ")));
    }
    if let (Some(s), Some(how)) = (&m.server, &server) {
        t.push(format!(
            "tools: {} (their calls need your Allow in each chat{})",
            s.tools.join(", "),
            if s.asks_always.is_empty() {
                String::new()
            } else {
                format!("; {} ask every time", s.asks_always.join(", "))
            }
        ));
        t.push(format!("server: {how}; it runs as you, with your rights, outside the editor"));
        t.push("the tools reach chats with an installed agent (Claude, Codex, …), not the built-in assistant".into());
    }
    t.push(format!(
        "network: {} · files: {}",
        if perms.network.is_empty() { "none".into() } else { perms.network.join(", ") },
        perms.files
    ));
    for s in &m.secrets {
        t.push(format!("needs {} ({}): get it at {}", s.label, s.env, s.url));
    }
    if !e.reviewed {
        t.push("This integration is not reviewed by the registry's maintainers: it runs its publisher's code on this computer.".into());
    }
    (json!({"entry": e, "server": server}), t.join("\n"))
}

/// Registry text (names, descriptions, revocation reasons, errors) is shown, as text and as JSON, with its control
/// and text-direction characters written out, so nothing it holds can rewrite the terminal around what the person
/// agrees to.
pub fn run(cmd: &IntegrationsCmd) -> Out {
    run_cmd(cmd).map(|(v, text)| (integ::shown_json(v), integ::shown(&text))).map_err(|mut f| {
        f.message = integ::shown(&f.message);
        f.details = integ::shown_json(std::mem::take(&mut f.details));
        f
    })
}

fn run_cmd(cmd: &IntegrationsCmd) -> Out {
    let st = store()?;
    match cmd {
        IntegrationsCmd::List { registry: addr } => {
            let installed = st.list();
            let (reg, err) = match registry(addr) {
                Ok(r) => {
                    for (id, why) in integ::apply_revocations(&st, &r) {
                        eprintln!("turned off {id}: the registry revoked it ({})", integ::shown(&why));
                    }
                    (Some(r), None)
                }
                Err(e) => (None, Some(e.message)),
            };
            let installed = if reg.is_some() { st.list() } else { installed };
            let mut lines = Vec::new();
            if let Some(r) = &reg {
                let mut entries: Vec<&integ::Entry> = r.entries.iter().collect();
                entries.sort_by_key(|e| (!e.reviewed, e.manifest.id.clone()));
                for e in entries {
                    let kind = match (e.manifest.skills.is_empty(), e.manifest.server.is_some()) {
                        (false, true) => "skills + tools",
                        (true, true) => "tools",
                        _ => "skills",
                    };
                    let state = installed
                        .iter()
                        .find(|i| i.manifest.id == e.manifest.id)
                        .map(|i| {
                            if i.revoked.is_some() {
                                " [installed, revoked]"
                            } else if i.enabled {
                                " [installed]"
                            } else {
                                " [installed, off]"
                            }
                        })
                        .unwrap_or("");
                    lines.push(format!(
                        "{:<22} {:<15} {}{}{}",
                        e.manifest.id,
                        kind,
                        e.manifest.description,
                        if e.reviewed { "" } else { " (not reviewed)" },
                        state
                    ));
                }
            }
            if let Some(e) = &err {
                lines.push(format!("The registry could not be reached: {e}. Installed integrations still work."));
                for i in &installed {
                    lines.push(format!("{:<22} installed {}", i.manifest.id, i.manifest.version));
                }
            }
            Ok((json!({"registry": reg, "installed": installed, "error": err}), lines.join("\n")))
        }
        IntegrationsCmd::Show { id, registry: addr } => {
            let r = registry(addr)?;
            let e = r
                .entry(id)
                .ok_or_else(|| Fail::new("integrations.unknown", format!("the registry has no integration `{id}`")))?;
            let (mut v, mut text) = details(e, integ::find_node().is_some());
            let set = ove_tools::integrations::secrets::status(
                &Keychain,
                id,
                &e.manifest.secrets.iter().map(|s| s.env.clone()).collect::<Vec<_>>(),
            );
            v["secretsSet"] = json!(set);
            if let Some(i) = st.get(id) {
                text.push_str(&format!(
                    "\ninstalled: {} ({})",
                    i.manifest.version,
                    if i.enabled { "on" } else { "off" }
                ));
            }
            Ok((v, text))
        }
        IntegrationsCmd::Install { id, yes, sha256, skills_only, registry: addr }
        | IntegrationsCmd::Update { id, yes, sha256, skills_only, registry: addr } => {
            let is_update = matches!(cmd, IntegrationsCmd::Update { .. });
            let r = registry(addr)?;
            let e = r
                .entry(id)
                .ok_or_else(|| Fail::new("integrations.unknown", format!("the registry has no integration `{id}`")))?;
            let node = integ::find_node();
            let verb = if is_update { "update" } else { "install" };
            if !yes || sha256.as_deref() != Some(e.manifest_sha256.as_str()) {
                let (v, mut text) = details(e, node.is_some());
                if is_update && let Some(old) = st.get(id) {
                    let d = integ::diff(&old.manifest, &e.manifest);
                    text.push_str(&format!(
                        "\nchanges from {}: {}",
                        old.manifest.version,
                        serde_json::to_string(&d).unwrap_or_default()
                    ));
                }
                text.push_str(&format!(
                    "\n\nTo {verb} exactly this, run:\n  ove integrations {verb} {id} --yes --sha256 {}",
                    e.manifest_sha256
                ));
                if *yes {
                    return Err(Fail::new(
                        "integrations.changed",
                        format!("{text}\n(the --sha256 given does not match these details)"),
                    ));
                }
                return Ok((json!({"confirm": false, "details": v}), text));
            }
            let plan = integ::plan(&r, id, &e.manifest_sha256, node.as_deref()).map_err(conv)?;
            let now = ove_core::Clock::now_ms(&ove_core::SystemClock) as u64;
            let skills = skills_store()?;
            let done = if is_update {
                integ::update(&st, &skills, &plan, *skills_only, &Net, &integ::check_signature, now)
            } else {
                integ::install(&st, &skills, &plan, *skills_only, &Net, &integ::check_signature, now)
            }
            .map_err(conv)?;
            let text = format!(
                "{}ed {} {} ({} skill(s){})",
                verb.trim_end_matches('e'),
                done.manifest.id,
                done.manifest.version,
                done.skills.len(),
                if done.server_bin.is_some() { ", tool server ready" } else { "" }
            );
            Ok((json!({"installed": done}), text))
        }
        IntegrationsCmd::Remove { id } => {
            let i =
                st.get(id).ok_or_else(|| Fail::new("integrations.notInstalled", format!("`{id}` is not installed")))?;
            let left = ove_agents::integrations::disconnect_all(&i.connected, id);
            let r = integ::remove(&st, &skills_store()?, &Keychain, id).map_err(conv)?;
            let kept = if r.kept_skills.is_empty() {
                String::new()
            } else {
                format!("; kept your edited skills: {}", r.kept_skills.join(", "))
            };
            let left_text = if left.is_empty() {
                String::new()
            } else {
                format!("\nstill in an agent's configuration (remove it there): {}", left.join("; "))
            };
            Ok((json!({"removed": r, "notDisconnected": left}), format!("removed {id}{kept}{left_text}")))
        }
        IntegrationsCmd::Connect { id, agent } => {
            known_agent(agent)?;
            let i =
                st.get(id).ok_or_else(|| Fail::new("integrations.notInstalled", format!("`{id}` is not installed")))?;
            if i.revoked.is_some() || i.server_bin.is_none() {
                return Err(Fail::new(
                    "integrations.noServer",
                    format!("`{id}` has no tool server that can run here (revoked, or skills only)"),
                ));
            }
            let ove = std::env::current_exe().map_err(|e| Fail::new("io", e.to_string()))?;
            let env = ove_agents::clients::ClientEnv::from_process();
            ove_agents::integrations::connect(
                agent,
                ove_agents::integrations::program(agent).as_deref(),
                &env,
                &ove,
                id,
                &ove_agents::Limits::default(),
            )
            .map_err(|e| Fail::new("integrations.connect", e))?;
            integ::set_connected(&st, id, agent, true).map_err(conv)?;
            let name = ove_agents::integrations::server_name(id);
            Ok((json!({"agent": agent, "server": name}), format!("added {id} to {agent} as {name}")))
        }
        IntegrationsCmd::Disconnect { id, agent } => {
            known_agent(agent)?;
            let env = ove_agents::clients::ClientEnv::from_process();
            let removed = ove_agents::integrations::disconnect(
                agent,
                ove_agents::integrations::program(agent).as_deref(),
                &env,
                id,
                &ove_agents::Limits::default(),
            )
            .map_err(|e| Fail::new("integrations.connect", e))?;
            if st.get(id).is_some() {
                integ::set_connected(&st, id, agent, false).map_err(conv)?;
            }
            let text =
                if removed { format!("removed {id} from {agent}") } else { format!("{agent} did not have {id}") };
            Ok((json!({"agent": agent, "removed": removed}), text))
        }
        IntegrationsCmd::Off { id } | IntegrationsCmd::On { id } => {
            let on = matches!(cmd, IntegrationsCmd::On { .. });
            let i = integ::set_enabled(&st, id, on).map_err(conv)?;
            Ok((json!(i), format!("{id} is {}", if i.enabled { "on" } else { "off" })))
        }
        IntegrationsCmd::Secret { id, env } => {
            let i =
                st.get(id).ok_or_else(|| Fail::new("integrations.notInstalled", format!("`{id}` is not installed")))?;
            if !i.manifest.secrets.iter().any(|s| &s.env == env) {
                return Err(Fail::new("integrations.secret", format!("`{id}` declares no secret {env}")));
            }
            let mut value = String::new();
            std::io::stdin().read_to_string(&mut value).map_err(|e| Fail::new("io", e.to_string()))?;
            Keychain.set(id, env, value.trim()).map_err(conv)?;
            Ok((json!({"set": true}), format!("saved {env} for {id} in the keychain")))
        }
        IntegrationsCmd::Registry { set } => {
            if let Some(url) = set {
                let config = ove_tools::session::config_dir()
                    .ok_or_else(|| Fail::new("integrations.config", "could not find the app's configuration folder"))?;
                integ::settings::set_registry(&config, url).map_err(conv)?;
            }
            let url = registry_address(&None);
            Ok((json!({"registry": url}), url))
        }
        IntegrationsCmd::Serve { .. } => Err(Fail::new("internal", "serve is started directly")),
    }
}

/// `ove integrations serve <id>`: the server's exit code, or an error before it started.
pub fn serve(id: &str) -> Result<i32, Fail> {
    let st = store()?;
    let l = integ::serve::launch(&st, &Keychain, id).map_err(conv)?;
    integ::serve::run_while_on(&l, &st, id).map_err(conv)
}
