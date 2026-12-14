//! Installing, updating, turning off, revoking and removing integrations (design D4, D9; tasks 2.2–2.5).

use std::path::{Path, PathBuf};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256, Sha512};

use super::secrets::SecretStore;
use super::{Entry, IntegrationStore, Manifest, Registry, extract, this_platform, write_json};
use crate::fail::Fail;
use crate::skills::catalog::Fetch;
use crate::skills::{Origin, SkillStore};

/// Checks a downloaded tool server's code signature: the program, and the team its manifest pins (macOS). The real
/// one is [`check_signature`]; tests pass their own.
pub type SignatureCheck<'a> = &'a dyn Fn(&Path, Option<&str>) -> Result<(), Fail>;

/// The system's signature check (design "Security review" 7): on macOS `codesign --verify --strict` and, when the
/// manifest pins one, the signing team; on Windows a valid Authenticode signature. An unsigned download is refused.
pub fn check_signature(program: &Path, team: Option<&str>) -> Result<(), Fail> {
    let unsigned = |why: String| {
        Fail::new(
            "integrations.unsigned",
            format!("{} is not signed as its manifest requires: {why}", program.display()),
        )
    };
    if cfg!(target_os = "macos") {
        let out = std::process::Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict"])
            .arg(program)
            .output()
            .map_err(|e| unsigned(format!("codesign could not run: {e}")))?;
        if !out.status.success() {
            return Err(unsigned(String::from_utf8_lossy(&out.stderr).trim().to_string()));
        }
        if let Some(team) = team {
            let info = std::process::Command::new("/usr/bin/codesign")
                .args(["-dv"])
                .arg(program)
                .output()
                .map_err(|e| unsigned(format!("codesign could not run: {e}")))?;
            let text = String::from_utf8_lossy(&info.stderr);
            let found = text.lines().find_map(|l| l.strip_prefix("TeamIdentifier=")).unwrap_or("none");
            if found != team {
                return Err(unsigned(format!("signed by team {found}, the manifest pins {team}")));
            }
        }
        return Ok(());
    }
    if cfg!(target_os = "windows") {
        let script = "param($p) (Get-AuthenticodeSignature -LiteralPath $p).Status";
        let out = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .arg(program)
            .output()
            .map_err(|e| unsigned(format!("PowerShell could not run: {e}")))?;
        let status = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if status != "Valid" {
            return Err(unsigned(format!("Authenticode says {status}")));
        }
        return Ok(());
    }
    Err(unsigned("signatures are not checked on this system".into()))
}

/// Largest skill file or manifest read.
const MAX_TEXT_BYTES: usize = 1024 * 1024;
/// Largest tool server package or download.
const MAX_SERVER_BYTES: usize = 200 * 1024 * 1024;

/// An installed integration (`<config>/integrations/<id>/ledger.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Installed {
    pub manifest: Manifest,
    pub manifest_sha256: String,
    /// The registry address it came from.
    pub registry: String,
    pub installed_ms: u64,
    pub enabled: bool,
    /// The person chose not to be asked before its tools run (never for unreviewed integrations or `asksAlways` tools).
    #[serde(default)]
    pub dont_ask: bool,
    pub reviewed: bool,
    /// The skill ids written to the skill store, with the SHA-256 of what was written.
    #[serde(default)]
    pub skills: Vec<(String, String)>,
    /// The tool server's program, relative to the integration's folder (`server/dist/server.js`, `server/tool`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_bin: Option<String>,
    /// Set when the registry revoked it: the reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked: Option<String>,
}

impl Installed {
    /// Whether chats may start its tool server.
    pub fn runnable(&self) -> bool {
        self.enabled && self.revoked.is_none() && self.server_bin.is_some()
    }
}

/// What installing an entry will do, shown to the person before they confirm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub entry: Entry,
    pub registry: String,
    /// Why the tool server cannot be installed here (no download for this platform, no Node.js); the skills can.
    pub server_unavailable: Option<String>,
}

/// What changed between two versions, for the update offer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestDiff {
    pub added_hosts: Vec<String>,
    pub removed_hosts: Vec<String>,
    pub files: Option<(String, String)>,
    pub added_secrets: Vec<String>,
    pub added_tools: Vec<String>,
    pub removed_tools: Vec<String>,
    pub server_changed: bool,
}

pub fn diff(old: &Manifest, new: &Manifest) -> ManifestDiff {
    let hosts = |m: &Manifest| m.permissions.as_ref().map(|p| p.network.clone()).unwrap_or_default();
    let files = |m: &Manifest| m.permissions.as_ref().map(|p| p.files.clone()).unwrap_or_else(|| "none".into());
    let tools = |m: &Manifest| m.server.as_ref().map(|s| s.tools.clone()).unwrap_or_default();
    let secrets = |m: &Manifest| m.secrets.iter().map(|s| s.env.clone()).collect::<Vec<_>>();
    let minus = |a: Vec<String>, b: &[String]| a.into_iter().filter(|x| !b.contains(x)).collect::<Vec<_>>();
    let (oh, nh) = (hosts(old), hosts(new));
    let (ot, nt) = (tools(old), tools(new));
    ManifestDiff {
        added_hosts: minus(nh.clone(), &oh),
        removed_hosts: minus(oh, &nh),
        files: (files(old) != files(new)).then(|| (files(old), files(new))),
        added_secrets: minus(secrets(new), &secrets(old)),
        added_tools: minus(nt.clone(), &ot),
        removed_tools: minus(ot, &nt),
        server_changed: old.server.as_ref().map(|s| (&s.node, &s.download))
            != new.server.as_ref().map(|s| (&s.node, &s.download)),
    }
}

fn sha256_hex(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

fn sha512_integrity(b: &[u8]) -> String {
    format!("sha512-{}", base64::engine::general_purpose::STANDARD.encode(Sha512::digest(b)))
}

/// Plans installing `id` from `reg`. `seen_sha256` is the manifest hash the person saw in the details: install pins it,
/// so a registry that changes in between is refused (`integrations.changed`). `node` is the Node.js program found on
/// this computer, if any.
pub fn plan(reg: &Registry, id: &str, seen_sha256: &str, node: Option<&Path>) -> Result<Plan, Fail> {
    let entry = reg
        .entry(id)
        .ok_or_else(|| Fail::new("integrations.unknown", format!("the registry has no integration `{id}`")))?
        .clone();
    if let Some(r) = reg.revoked.iter().find(|r| r.id == id) {
        return Err(Fail::new("integrations.revoked", format!("`{id}` was revoked by the registry: {}", r.reason)));
    }
    if entry.manifest_sha256 != seen_sha256 {
        return Err(Fail::new(
            "integrations.changed",
            format!(
                "`{id}` changed in the registry since its details were shown; look at them again before installing"
            ),
        ));
    }
    let server_unavailable = entry.manifest.server.as_ref().and_then(|s| {
        if s.node.is_some() {
            node.is_none()
                .then(|| "this integration's tools need Node.js, which is not installed (nodejs.org)".to_string())
        } else {
            (!s.download.contains_key(this_platform()))
                .then(|| format!("this integration's tools are not offered for {}", this_platform()))
        }
    });
    Ok(Plan { entry, registry: reg.url.clone(), server_unavailable })
}

/// Fetches a file the registry pins by SHA-256.
fn fetch_pinned(reg_url: &str, legacy: bool, path: &str, sha: &str, net: &dyn Fetch) -> Result<Vec<u8>, Fail> {
    let r = Registry { url: reg_url.into(), entries: vec![], revoked: vec![], skipped: vec![], legacy };
    let url = r.file_url(path);
    let bytes = net.get(&url, MAX_TEXT_BYTES)?;
    if sha256_hex(&bytes) != sha {
        return Err(Fail::new(
            "integrations.tampered",
            format!("{path} does not match the registry's hash; nothing was installed (try again in a few minutes)"),
        )
        .details(serde_json::json!({"file": path})));
    }
    Ok(bytes)
}

/// Downloads and unpacks the tool server into `dest`; returns its program, relative to the integration's folder.
fn fetch_server(m: &Manifest, dest: &Path, net: &dyn Fetch, verify: SignatureCheck) -> Result<Option<String>, Fail> {
    let Some(s) = &m.server else { return Ok(None) };
    if let Some(n) = &s.node {
        let bytes = net.get(&n.tarball, MAX_SERVER_BYTES)?;
        if sha512_integrity(&bytes) != n.integrity {
            return Err(Fail::new(
                "integrations.tampered",
                format!("{}'s package file does not match its pinned SHA-512; nothing was installed", m.id),
            )
            .details(serde_json::json!({"file": n.tarball})));
        }
        extract::tgz(&bytes, dest, Some("package"), &n.bin)?;
        return Ok(Some(format!("server/{}", n.bin)));
    }
    let Some(d) = s.download.get(this_platform()) else { return Ok(None) };
    let bytes = net.get(&d.url, MAX_SERVER_BYTES)?;
    if sha256_hex(&bytes) != d.sha256 {
        return Err(Fail::new(
            "integrations.tampered",
            format!("{}'s {} download does not match its pinned SHA-256; nothing was installed", m.id, this_platform()),
        )
        .details(serde_json::json!({"file": d.url})));
    }
    let lower = d.url.to_ascii_lowercase();
    if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        extract::tgz(&bytes, dest, None, &d.bin)?;
    } else if lower.ends_with(".zip") {
        extract::zip(&bytes, dest, &d.bin)?;
    } else {
        extract::single(&bytes, dest, &d.bin)?;
    }
    verify(&dest.join(&d.bin), d.macos_team_id.as_deref())?;
    Ok(Some(format!("server/{}", d.bin)))
}

/// Everything verified, written into `staging`: the manifest, the tool server, and the skills' texts (returned).
struct Fetched {
    manifest_bytes: Vec<u8>,
    skills: Vec<(String, String)>,
    server_bin: Option<String>,
}

fn fetch_all(
    plan: &Plan,
    staging: &Path,
    with_server: bool,
    net: &dyn Fetch,
    verify: SignatureCheck,
) -> Result<Fetched, Fail> {
    let e = &plan.entry;
    let legacy = e.manifest_path.is_empty();
    let manifest_bytes = if legacy {
        serde_json::to_vec_pretty(&e.manifest).map_err(|x| Fail::new("integrations.io", x.to_string()))?
    } else {
        let bytes = fetch_pinned(&plan.registry, false, &e.manifest_path, &e.manifest_sha256, net)?;
        let m: Manifest = serde_json::from_slice(&bytes)
            .map_err(|x| Fail::new("integrations.tampered", format!("the manifest cannot be read: {x}")))?;
        if m != e.manifest {
            return Err(Fail::new("integrations.tampered", "the manifest differs from the registry's index"));
        }
        bytes
    };
    let mut skills = Vec::new();
    for pin in &e.skills {
        let bytes = fetch_pinned(&plan.registry, legacy, &pin.path, &pin.sha256, net)?;
        let text = String::from_utf8(bytes)
            .map_err(|_| Fail::new("integrations.tampered", format!("{} is not UTF-8 text", pin.path)))?;
        // The skill's id: its folder's name (`skills/<name>/SKILL.md`), else the file's stem.
        let p = Path::new(&pin.path);
        let base = if p.file_name().is_some_and(|n| n == "SKILL.md") { p.parent() } else { Some(p) }
            .and_then(|q| q.file_stem().or_else(|| q.file_name()))
            .and_then(|s| s.to_str())
            .unwrap_or("skill")
            .to_string();
        skills.push((base, text));
    }
    let server_bin = if with_server { fetch_server(&e.manifest, &staging.join("server"), net, verify)? } else { None };
    Ok(Fetched { manifest_bytes, skills, server_bin })
}

fn remove_dir(p: &Path) {
    if p.exists()
        && let Err(e) = std::fs::remove_dir_all(p)
    {
        tracing::warn!(path = %p.display(), error = %e, "could not remove a folder");
    }
}

/// Writes the integration's skills to the skill store; on a failure removes the ones it wrote.
fn write_skills(
    skills: &SkillStore,
    id: &str,
    registry: &str,
    texts: &[(String, String)],
) -> Result<Vec<(String, String)>, Fail> {
    let mut written = Vec::new();
    for (base, text) in texts {
        let sid = skills.free_id(base);
        match skills.write(&sid, text, Origin::Integration { id: id.into(), registry: registry.into() }, None) {
            Ok(s) => written.push((sid, s.sha256)),
            Err(e) => {
                for (w, _) in &written {
                    let _ = skills.remove(w);
                }
                return Err(e);
            }
        }
    }
    Ok(written)
}

/// Installs a planned integration (all or nothing). `skills_only` installs without the tool server when
/// [`Plan::server_unavailable`] says it cannot run here.
pub fn install(
    store: &IntegrationStore,
    skills: &SkillStore,
    plan: &Plan,
    skills_only: bool,
    net: &dyn Fetch,
    verify: SignatureCheck,
    now_ms: u64,
) -> Result<Installed, Fail> {
    let m = &plan.entry.manifest;
    let dir = store.dir(&m.id);
    if dir.exists() {
        return Err(Fail::new("integrations.installed", format!("`{}` is already installed; update it instead", m.id)));
    }
    if plan.server_unavailable.is_some() && !skills_only {
        return Err(Fail::new("integrations.serverUnavailable", plan.server_unavailable.clone().unwrap_or_default()));
    }
    std::fs::create_dir_all(&store.root).map_err(|e| Fail::new("integrations.io", e.to_string()))?;
    let staging = store.root.join(format!(".staging-{}", m.id));
    remove_dir(&staging);
    let done = (|| {
        std::fs::create_dir_all(&staging).map_err(|e| Fail::new("integrations.io", e.to_string()))?;
        let f = fetch_all(plan, &staging, plan.server_unavailable.is_none(), net, verify)?;
        std::fs::write(staging.join("integration.json"), &f.manifest_bytes)
            .map_err(|e| Fail::new("integrations.io", e.to_string()))?;
        std::fs::create_dir_all(staging.join("out")).map_err(|e| Fail::new("integrations.io", e.to_string()))?;
        let mut installed = Installed {
            manifest: m.clone(),
            manifest_sha256: plan.entry.manifest_sha256.clone(),
            registry: plan.registry.clone(),
            installed_ms: now_ms,
            enabled: true,
            dont_ask: false,
            reviewed: plan.entry.reviewed,
            skills: vec![],
            server_bin: f.server_bin,
            revoked: None,
        };
        write_json(&staging.join("ledger.json"), &installed)?;
        std::fs::rename(&staging, &dir).map_err(|e| Fail::new("integrations.io", e.to_string()))?;
        // Skills last: undone with the folder if they cannot be written.
        match write_skills(skills, &m.id, &plan.registry, &f.skills) {
            Ok(written) => {
                installed.skills = written;
                store.save(&installed)?;
                Ok(installed)
            }
            Err(e) => {
                remove_dir(&dir);
                Err(e)
            }
        }
    })();
    if done.is_err() {
        remove_dir(&staging);
    }
    done
}

/// Installs a newer version over an installed one. Skills the person edited are kept, and the new text is added as a
/// copy; the old version keeps working until the new one is fully in place.
pub fn update(
    store: &IntegrationStore,
    skills: &SkillStore,
    plan: &Plan,
    skills_only: bool,
    net: &dyn Fetch,
    verify: SignatureCheck,
    now_ms: u64,
) -> Result<Installed, Fail> {
    let m = &plan.entry.manifest;
    let old = store
        .get(&m.id)
        .ok_or_else(|| Fail::new("integrations.notInstalled", format!("`{}` is not installed", m.id)))?;
    if plan.server_unavailable.is_some() && !skills_only {
        return Err(Fail::new("integrations.serverUnavailable", plan.server_unavailable.clone().unwrap_or_default()));
    }
    let dir = store.dir(&m.id);
    let staging = store.root.join(format!(".staging-{}", m.id));
    let previous = store.root.join(format!(".previous-{}", m.id));
    remove_dir(&staging);
    remove_dir(&previous);
    let result = (|| {
        std::fs::create_dir_all(&staging).map_err(|e| Fail::new("integrations.io", e.to_string()))?;
        let f = fetch_all(plan, &staging, plan.server_unavailable.is_none(), net, verify)?;
        std::fs::write(staging.join("integration.json"), &f.manifest_bytes)
            .map_err(|e| Fail::new("integrations.io", e.to_string()))?;
        // The output folder carries over.
        let out = dir.join("out");
        if out.exists() {
            std::fs::rename(&out, staging.join("out")).map_err(|e| Fail::new("integrations.io", e.to_string()))?;
        } else {
            std::fs::create_dir_all(staging.join("out")).map_err(|e| Fail::new("integrations.io", e.to_string()))?;
        }
        // Skills: an unedited one is replaced in place; an edited one is kept and the update comes as a copy.
        let mut kept = Vec::new();
        let mut written = Vec::new();
        for (base, text) in &f.skills {
            let mine = old.skills.iter().find(|(sid, _)| sid == base || sid.starts_with(&format!("{base}-")));
            match mine.and_then(|(sid, sha)| skills.get(sid).ok().map(|s| (sid.clone(), sha.clone(), s))) {
                Some((sid, sha, s)) if s.sha256 == sha => {
                    let s = skills.write(
                        &sid,
                        text,
                        Origin::Integration { id: m.id.clone(), registry: plan.registry.clone() },
                        None,
                    )?;
                    written.push((sid, s.sha256));
                }
                Some((sid, _, _)) => {
                    kept.push(sid);
                    written.extend(write_skills(
                        skills,
                        &m.id,
                        &plan.registry,
                        std::slice::from_ref(&(base.clone(), text.clone())),
                    )?);
                }
                None => written.extend(write_skills(
                    skills,
                    &m.id,
                    &plan.registry,
                    std::slice::from_ref(&(base.clone(), text.clone())),
                )?),
            }
        }
        let installed = Installed {
            manifest: m.clone(),
            manifest_sha256: plan.entry.manifest_sha256.clone(),
            registry: plan.registry.clone(),
            installed_ms: now_ms,
            enabled: old.enabled,
            dont_ask: old.dont_ask && plan.entry.reviewed,
            reviewed: plan.entry.reviewed,
            skills: written.into_iter().chain(kept.into_iter().map(|k| (k, String::new()))).collect(),
            server_bin: f.server_bin,
            revoked: None,
        };
        write_json(&staging.join("ledger.json"), &installed)?;
        std::fs::rename(&dir, &previous).map_err(|e| Fail::new("integrations.io", e.to_string()))?;
        if let Err(e) = std::fs::rename(&staging, &dir) {
            let _ = std::fs::rename(&previous, &dir);
            return Err(Fail::new("integrations.io", e.to_string()));
        }
        remove_dir(&previous);
        Ok(installed)
    })();
    if result.is_err() {
        remove_dir(&staging);
    }
    result
}

/// What removing left behind: skills the person edited, kept as local skills.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoveReport {
    pub removed_skills: Vec<String>,
    pub kept_skills: Vec<String>,
}

/// Removes an integration: its folder (server, output, ledger), its secrets, and the skills it installed that the
/// person did not edit. Edited skills are kept, marked as the person's own.
pub fn remove(
    store: &IntegrationStore,
    skills: &SkillStore,
    secrets: &dyn SecretStore,
    id: &str,
) -> Result<RemoveReport, Fail> {
    let i = store.get(id).ok_or_else(|| Fail::new("integrations.notInstalled", format!("`{id}` is not installed")))?;
    let mut report = RemoveReport::default();
    for (sid, sha) in &i.skills {
        match skills.get(sid) {
            Ok(s) if !sha.is_empty() && s.sha256 == *sha => {
                skills.remove(sid)?;
                report.removed_skills.push(sid.clone());
            }
            Ok(_) => {
                // Edited: the person's own now.
                let mut ledger = skills.ledger();
                if let Some(row) = ledger.skills.get_mut(sid) {
                    row.origin = Origin::Local;
                    skills.save_ledger(&ledger)?;
                }
                report.kept_skills.push(sid.clone());
            }
            Err(_) => {}
        }
    }
    for s in &i.manifest.secrets {
        secrets.delete(id, &s.env)?;
    }
    std::fs::remove_dir_all(store.dir(id)).map_err(|e| Fail::new("integrations.io", e.to_string()))?;
    Ok(report)
}

fn change(store: &IntegrationStore, id: &str, f: impl FnOnce(&mut Installed)) -> Result<Installed, Fail> {
    let mut i =
        store.get(id).ok_or_else(|| Fail::new("integrations.notInstalled", format!("`{id}` is not installed")))?;
    f(&mut i);
    store.save(&i)?;
    Ok(i)
}

/// Turns an integration on or off (a revoked one stays off).
pub fn set_enabled(store: &IntegrationStore, id: &str, on: bool) -> Result<Installed, Fail> {
    change(store, id, |i| i.enabled = on && i.revoked.is_none())
}

/// The "Don't ask" switch: refused for unreviewed integrations (design "Security review" 3).
pub fn set_dont_ask(store: &IntegrationStore, id: &str, on: bool) -> Result<Installed, Fail> {
    let i = store.get(id).ok_or_else(|| Fail::new("integrations.notInstalled", format!("`{id}` is not installed")))?;
    if on && !i.reviewed {
        return Err(Fail::new(
            "integrations.unreviewed",
            format!("`{id}` is not reviewed: its tools always ask before they run"),
        ));
    }
    change(store, id, |i| i.dont_ask = on)
}

/// Turns off every installed integration the registry revoked; returns them with the reason.
pub fn apply_revocations(store: &IntegrationStore, reg: &Registry) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for r in &reg.revoked {
        if let Some(i) = store.get(&r.id)
            && i.revoked.as_deref() != Some(&r.reason)
            && change(store, &r.id, |i| {
                i.enabled = false;
                i.revoked = Some(r.reason.clone());
            })
            .is_ok()
        {
            out.push((r.id.clone(), r.reason.clone()));
        }
    }
    out
}

/// The program an installed integration's server runs as (absolute).
pub fn server_program(store: &IntegrationStore, i: &Installed) -> Option<PathBuf> {
    i.server_bin.as_ref().map(|b| store.dir(&i.manifest.id).join(b))
}
