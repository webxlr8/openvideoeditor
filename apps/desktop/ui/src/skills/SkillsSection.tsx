// Settings → Skills: the playbooks agents read. Installed (builtin and catalog skills), Community (the catalog the
// person set, with install and update, each shown before it happens), and Local (the person's own skills, the ones
// the assistant saved, and drafts). Every skill can be opened in the editor and exported to other agents.
import { useCallback, useEffect, useState } from "react";

import type {
  CatalogView,
  SkillExportOutcome_Serialize as SkillExportOutcome,
  SkillInstallPreview,
  SkillRow_Serialize as SkillRow,
  SkillUpdateOffer,
  SkillsView_Serialize as SkillsView,
} from "../bindings";
import { commands } from "../bridge";
import { useT } from "../i18n";
import { tRich } from "../i18n/rich";
import { type ErrorSink, runCommand } from "../notify";
import { useModalKeys } from "../useModalKeys";
import "./skills.css";

type Tab = "installed" | "community" | "local";

const NEW_SKILL = `---
name: My skill
description: What this playbook does, and when an agent should use it.
---

1. First step.
2. Second step.
`;

/** What the editor shows: an existing skill (read-only when builtin), or a new one. */
type Editing = { id: string | null; text: string; readOnly: boolean; drafted: boolean };

function Badges({ s, update }: { s: SkillRow; update?: string }) {
  const t = useT();
  return (
    <span className="skill-badges">
      <span className="skill-badge" data-testid={`skill-source-${s.id}`}>
        {s.source}
      </span>
      {s.invalid && (
        <span className="skill-badge warn" data-testid={`skill-invalid-${s.id}`}>
          {t("skills.badge.invalid", { reason: s.invalid })}
        </span>
      )}
      {s.modified && (
        <span className="skill-badge" data-testid={`skill-modified-${s.id}`}>
          {t("skills.badge.modified")}
        </span>
      )}
      {update === "available" && <span className="skill-badge accent">{t("skills.badge.update")}</span>}
      {update === "modified" && <span className="skill-badge accent">{t("skills.badge.updateCopy")}</span>}
    </span>
  );
}

/** Removing a skill deletes its folder: one click on Remove only asks, naming the skill. The focus starts on Cancel
 * and Escape cancels. */
function RemoveSkillConfirm({ skill, onRemove, onCancel }: { skill: SkillRow; onRemove: () => void; onCancel: () => void }) {
  const t = useT();
  const box = useModalKeys<HTMLDivElement>(onCancel);
  const text = t("skills.remove.confirm", { name: skill.name, id: skill.id });
  return (
    <div ref={box} className="key-remove-confirm skill-remove-confirm" role="alertdialog" aria-label={text} data-testid="skill-remove-confirm">
      <p>{text}</p>
      <div className="key-remove-actions">
        <button className="btn primary warn" onClick={onRemove} data-testid="skill-remove-yes">
          {t("skills.remove.yes")}
        </button>
        <button className="btn" onClick={onCancel} data-testid="skill-remove-cancel" autoFocus>
          {t("skills.cancel")}
        </button>
      </div>
    </div>
  );
}

function ExportMenu({
  skill,
  view,
  onError,
}: {
  skill: SkillRow;
  view: SkillsView;
  onError: ErrorSink;
}) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const [results, setResults] = useState<SkillExportOutcome[]>([]);
  const run = (targets: string[], overwrite: boolean) =>
    runCommand(commands.skillExport(skill.id, targets, overwrite), setResults, onError);
  return (
    <span className="skill-export">
      <button
        className="btn"
        aria-expanded={open}
        data-testid={`skill-export-${skill.id}`}
        onClick={() => setOpen((o) => !o)}
      >
        {t("skills.export")}
      </button>
      {open && (
        <div className="skill-export-menu" data-testid={`skill-export-menu-${skill.id}`}>
          <p className="muted small">
            {tRich("skills.export.intro", { name: <span className="mono">ove-{skill.id}</span> })}
          </p>
          {view.targets.map((target) => (
            <div key={target.id} className="skill-export-row">
              <button
                className="btn"
                disabled={!target.available}
                data-testid={`skill-export-to-${target.id}`}
                onClick={() => run([target.id], false)}
              >
                {target.name}
              </button>
              {!target.available && (
                <span className="muted small" data-testid={`skill-export-reason-${target.id}`}>
                  {t("skills.export.unavailable", { reason: target.reason })}
                </span>
              )}
            </div>
          ))}
          {results.map((r) => (
            <div key={r.target} className="small" data-testid={`skill-export-result-${r.target}`}>
              {r.ok ? (
                tRich("skills.export.done", { name: r.name, file: <span className="mono">{r.file}</span> })
              ) : r.code === "export.modified" ? (
                <>
                  {t("skills.export.changed", { name: r.name })}{" "}
                  <button
                    className="btn"
                    data-testid={`skill-export-replace-${r.target}`}
                    onClick={() => run([r.target], true)}
                  >
                    {t("skills.export.replace")}
                  </button>
                </>
              ) : (
                t("skills.export.failed", { name: r.name, message: r.message })
              )}
            </div>
          ))}
        </div>
      )}
    </span>
  );
}

function Editor({
  editing,
  onSave,
  onCancel,
}: {
  editing: Editing;
  onSave: (text: string) => void;
  onCancel: () => void;
}) {
  const t = useT();
  const [text, setText] = useState(editing.text);
  const title = editing.id
    ? editing.readOnly
      ? t("skills.editor.readOnly", { id: editing.id })
      : editing.id
    : t("skills.new");
  return (
    <div className="skill-editor" data-testid="skill-editor">
      <h4>{title}</h4>
      <textarea
        className="mono"
        aria-label={title}
        autoFocus
        rows={18}
        value={text}
        readOnly={editing.readOnly}
        data-testid="skill-editor-text"
        onChange={(e) => setText(e.target.value)}
      />
      <div className="skill-actions">
        {!editing.readOnly && (
          <button className="btn primary" data-testid="skill-editor-save" onClick={() => onSave(text)}>
            {t("settings.save")}
          </button>
        )}
        <button className="btn" data-testid="skill-editor-close" onClick={onCancel}>
          {editing.readOnly ? t("skills.close") : t("skills.cancel")}
        </button>
      </div>
    </div>
  );
}

function Community({
  view,
  onError,
  onChanged,
}: {
  view: SkillsView;
  onError: ErrorSink;
  onChanged: () => void;
}) {
  const t = useT();
  const [url, setUrl] = useState(view.catalogUrl);
  const [catalog, setCatalog] = useState<CatalogView | null>(null);
  const [preview, setPreview] = useState<SkillInstallPreview | null>(null);
  const [offer, setOffer] = useState<SkillUpdateOffer | null>(null);
  const [message, setMessage] = useState<string | null>(null);

  const load = useCallback(() => {
    if (!view.catalogUrl) return;
    runCommand(commands.skillsCatalog(), setCatalog, (e) => {
      setCatalog(null);
      setMessage(e.message);
    });
  }, [view.catalogUrl]);
  useEffect(load, [load]);

  const saveUrl = () =>
    runCommand(
      commands.skillsSetCatalog(url.trim()),
      () => {
        setMessage(null);
        onChanged();
      },
      onError,
    );
  const fail = (e: { message: string }) => setMessage(e.message);

  if (!view.catalogUrl) {
    return (
      <div data-testid="skills-community-unset">
        <p className="muted small">{t("skills.community.unset")}</p>
        <div className="skill-actions">
          <input
            className="input"
            placeholder="https://…/catalog.json"
            value={url}
            data-testid="skills-catalog-url"
            onChange={(e) => setUrl(e.target.value)}
          />
          <button className="btn" data-testid="skills-catalog-save" onClick={saveUrl} disabled={!url.trim()}>
            {t("skills.community.use")}
          </button>
        </div>
      </div>
    );
  }

  return (
    <div data-testid="skills-community">
      <p className="muted small">
        {tRich("skills.community.catalog", { url: <span className="mono">{view.catalogUrl}</span> })}{" "}
        <button className="btn" data-testid="skills-catalog-refresh" onClick={load}>
          {t("skills.community.refresh")}
        </button>{" "}
        <button
          className="btn"
          data-testid="skills-catalog-clear"
          onClick={() => runCommand(commands.skillsSetCatalog(""), onChanged, onError)}
        >
          {t("skills.community.removeAddress")}
        </button>
      </p>
      <p className="muted small">{t("skills.community.note")}</p>
      {message && (
        <p className="small" role="status" data-testid="skills-community-message">
          {message}
        </p>
      )}
      {catalog === null && !message && <p className="muted small">{t("skills.community.loading")}</p>}
      <ul className="gen-jobs">
        {(catalog?.entries ?? []).map((e) => {
          const installed = view.skills.find((s) => s.kind === "catalog" && s.id === e.id);
          return (
            <li key={e.id} className="gen-job" data-testid={`catalog-${e.id}`}>
              <div className="gen-job-text">
                <span className="gen-job-prompt">{e.name}</span>
                <span className="muted small">
                  <span className="mono">{e.id}</span> · {e.description}
                </span>
              </div>
              {installed ? (
                <span className="muted small">{t("skills.community.installed")}</span>
              ) : (
                <button
                  className="btn"
                  data-testid={`catalog-install-${e.id}`}
                  onClick={() => runCommand(commands.skillInstallPreview(e.id), setPreview, fail)}
                >
                  {t("skills.community.install")}
                </button>
              )}
            </li>
          );
        })}
      </ul>
      {(catalog?.installed ?? [])
        .filter((r) => r.state === "available" || r.state === "modified")
        .map((r) => (
          <div key={r.id} className="skill-update" data-testid={`skill-update-${r.id}`}>
            {r.state === "available"
              ? t("skills.update.available", { id: r.id })
              : t("skills.update.availableCopy", { id: r.id })}{" "}
            <button
              className="btn"
              data-testid={`skill-update-review-${r.id}`}
              onClick={() => runCommand(commands.skillUpdateOffer(r.id), setOffer, fail)}
            >
              {t("skills.update.review")}
            </button>
          </div>
        ))}
      {preview && (
        <div className="skill-review" data-testid="skill-install-preview">
          <h4>{t("skills.install.title", { name: preview.name })}</h4>
          <p className="muted small">
            {tRich("skills.install.from", {
              url: <span className="mono">{preview.catalogUrl}</span>,
              sha: <span className="mono">{preview.sha256.slice(0, 16)}…</span>,
              id: <span className="mono">{preview.installAs}</span>,
            })}
          </p>
          <pre className="skill-text" data-testid="skill-install-text">
            {preview.text}
          </pre>
          <div className="skill-actions">
            <button
              className="btn primary"
              data-testid="skill-install-confirm"
              onClick={() =>
                runCommand(
                  commands.skillInstall(preview.id, preview.installAs, preview.sha256),
                  (s) => {
                    setPreview(null);
                    setMessage(t("skills.installed", { id: s.id }));
                    onChanged();
                    load();
                  },
                  fail,
                )
              }
            >
              {t("skills.install")}
            </button>
            <button className="btn" data-testid="skill-install-cancel" onClick={() => setPreview(null)}>
              {t("skills.cancel")}
            </button>
          </div>
        </div>
      )}
      {offer && (
        <div className="skill-review" data-testid="skill-update-offer">
          <h4>{t("skills.update.title", { id: offer.id })}</h4>
          <p className="muted small">
            {offer.asCopy
              ? t("skills.update.asCopy", { id: offer.id, installAs: offer.installAs })
              : t("skills.update.replaces", { id: offer.id })}
          </p>
          <pre className="skill-text skill-diff" data-testid="skill-update-diff">
            {offer.diff
              .filter((l) => l.op !== " ")
              .map((l, i) => (
                <div key={i} className={l.op === "+" ? "add" : "del"}>
                  {l.op}
                  {l.text}
                </div>
              ))}
          </pre>
          <div className="skill-actions">
            <button
              className="btn primary"
              data-testid="skill-update-accept"
              onClick={() =>
                runCommand(
                  commands.skillUpdateAccept(offer.id, offer.sha256),
                  (s) => {
                    setOffer(null);
                    setMessage(
                      offer.asCopy ? t("skills.update.installedAs", { id: s.id }) : t("skills.update.done", { id: s.id }),
                    );
                    onChanged();
                    load();
                  },
                  fail,
                )
              }
            >
              {t("skills.update.accept")}
            </button>
            <button className="btn" data-testid="skill-update-keep" onClick={() => setOffer(null)}>
              {t("skills.update.keep")}
            </button>
          </div>
        </div>
      )}
    </div>
  );
}

export function SkillsSection({ onError }: { onError: ErrorSink }) {
  const t = useT();
  const [view, setView] = useState<SkillsView | null>(null);
  const [tab, setTab] = useState<Tab>("installed");
  const [editing, setEditing] = useState<Editing | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [drafting, setDrafting] = useState(false);
  const [withChat, setWithChat] = useState(false);
  const [removing, setRemoving] = useState<string | null>(null);

  const refresh = useCallback(() => runCommand(commands.skillsView(), setView, onError), [onError]);
  useEffect(refresh, [refresh]);

  const draft = () => {
    setDrafting(true);
    setMessage(null);
    runCommand(
      commands.skillDraft(withChat).finally(() => setDrafting(false)),
      (text) => {
        setEditing({ id: null, text, readOnly: false, drafted: true });
        setMessage(t("skills.draft.message"));
      },
      (e) => setMessage(e.message),
    );
  };

  const open = (s: SkillRow) =>
    runCommand(
      commands.skillText(s.id),
      (text) => setEditing({ id: s.id, text, readOnly: s.builtin, drafted: false }),
      onError,
    );
  const save = (text: string) => {
    if (!editing) return;
    runCommand(
      commands.skillSave(editing.id, text, editing.drafted),
      (s) => {
        setEditing(null);
        setMessage(t("skills.saved", { id: s.id }));
        refresh();
      },
      onError,
    );
  };
  const remove = (s: SkillRow) => {
    setRemoving(null);
    runCommand(
      commands.skillRemove(s.id),
      () => {
        setMessage(t("skills.removed", { id: s.id }));
        refresh();
      },
      onError,
    );
  };

  if (!view) return <p className="muted small">{t("skills.reading")}</p>;
  const installed = view.skills.filter((s) => s.kind === "builtin" || s.kind === "catalog");
  const local = view.skills.filter((s) => s.kind !== "builtin" && s.kind !== "catalog");
  const rows = (list: SkillRow[]) => (
    <ul className="gen-jobs" data-testid={`skills-list-${tab}`}>
      {list.map((s) => (
        <li key={s.id} className="gen-job" data-testid={`skill-${s.id}`}>
          <div className="gen-job-text">
            <span className="gen-job-prompt">{s.name}</span>
            <span className="muted small">
              <span className="mono">{s.id}</span> · {s.description}
            </span>
            <Badges s={s} />
          </div>
          <div className="skill-actions">
            <button className="btn" data-testid={`skill-open-${s.id}`} onClick={() => open(s)}>
              {s.builtin ? t("skills.view") : t("skills.edit")}
            </button>
            {!s.invalid && <ExportMenu skill={s} view={view} onError={onError} />}
            {!s.builtin && (
              <button className="btn" data-testid={`skill-remove-${s.id}`} onClick={() => setRemoving(s.id)}>
                {t("settings.remove")}
              </button>
            )}
          </div>
          {removing === s.id && (
            <RemoveSkillConfirm skill={s} onRemove={() => remove(s)} onCancel={() => setRemoving(null)} />
          )}
        </li>
      ))}
    </ul>
  );

  return (
    <div data-testid="skills-section">
      <p className="muted small">
        {tRich("skills.intro", { command: <span className="mono">ove mcp</span> })}
      </p>
      {view.validCount > view.indexCap && (
        <p className="small warn" data-testid="skills-cap-warning">
          {t("skills.capWarning", { count: view.validCount, cap: view.indexCap, tool: "list_skills" })}
        </p>
      )}
      <div className="skill-tabs" role="tablist">
        {(
          [
            ["installed", "skills.tab.installed"],
            ["community", "skills.tab.community"],
            ["local", "skills.tab.local"],
          ] as const
        ).map(([id, label]) => (
          <button
            key={id}
            role="tab"
            aria-selected={tab === id}
            className={`btn${tab === id ? " active" : ""}`}
            data-testid={`skills-tab-${id}`}
            onClick={() => setTab(id)}
          >
            {t(label)}
          </button>
        ))}
      </div>
      {message && (
        <p className="small" role="status" data-testid="skills-message">
          {message}
        </p>
      )}
      {editing && (
        <Editor key={editing.id ?? "new"} editing={editing} onSave={save} onCancel={() => setEditing(null)} />
      )}
      {tab === "installed" && rows(installed)}
      {tab === "community" && <Community view={view} onError={onError} onChanged={refresh} />}
      {tab === "local" && (
        <>
          <button
            className="btn"
            data-testid="skill-new"
            onClick={() => setEditing({ id: null, text: NEW_SKILL, readOnly: false, drafted: false })}
          >
            {t("skills.new")}
          </button>{" "}
          <button className="btn" data-testid="skill-draft" onClick={draft} disabled={drafting}>
            {drafting ? t("skills.drafting") : t("skills.draft")}
          </button>{" "}
          <label className="small">
            <input
              type="checkbox"
              checked={withChat}
              data-testid="skill-draft-chat"
              onChange={(e) => setWithChat(e.target.checked)}
            />{" "}
            {t("skills.draft.withChat")}
          </label>
          <p className="muted small">{t("skills.draft.note")}</p>
          {local.length === 0 && <p className="muted small">{t("skills.local.none")}</p>}
          {rows(local)}
        </>
      )}
      <p className="muted small">
        {tRich("skills.folder", { path: <span className="mono">{view.root}</span> })}
      </p>
    </div>
  );
}
