// Settings → Integrations (add-integrations-marketplace task 4.2): what is installed (read without any request), the
// registry's list (fetched only when the person asks), an integration's details and permissions before install or
// update, secrets (only whether each is set), giving installed agents the tools, and the registry address.
// Security review 6 and 13: manifest text is rendered as text, links are clickable only when https, errors from the
// native side are shown as text.
import { useCallback, useEffect, useRef, useState } from "react";

import type {
  AgentRow,
  AppError,
  DetailsView_Serialize as DetailsView,
  DiffView_Serialize as DiffView,
  EntryRow_Serialize as EntryRow,
  InstalledRow_Serialize as InstalledRow,
  IntegrationsView_Serialize as IntegrationsView,
  RegistryView_Serialize as RegistryView,
  RemoveOutcome,
} from "../bindings";
import { commands } from "../bridge";
import { type MessageKey, errorText, useT } from "../i18n";
import { type ErrorSink, runCommand } from "../notify";
import "../skills/skills.css";
import "./integrations.css";

type Kind = "all" | "skills" | "tools" | "skillsAndTools";

const KIND_LABEL: Record<string, MessageKey> = {
  all: "integrations.settings.kind.all",
  skills: "integrations.settings.kind.skills",
  tools: "integrations.settings.kind.tools",
  skillsAndTools: "integrations.settings.kind.skillsAndTools",
};

const FILES_LABEL: Record<string, MessageKey> = {
  none: "integrations.settings.files.none",
  own: "integrations.settings.files.own",
  any: "integrations.settings.files.any",
};

const NODE_URL = "https://nodejs.org";

/** A skill as its manifest names it (`skills/<name>/SKILL.md`): the folder's name, the id it installs under. */
export function skillName(path: string): string {
  const parts = path.split("/");
  const file = parts[parts.length - 1] ?? path;
  if (file === "SKILL.md" && parts.length > 1) return parts[parts.length - 2] ?? path;
  return file.replace(/\.md$/i, "");
}
/** Windows' Credential Manager has no per-app access control (design "Security review" 1): the details say so. */
const onWindows = () => typeof navigator !== "undefined" && /^win/i.test(navigator.platform);

/** Whether a manifest's address may be opened: https only (Security review 13). */
export function isHttps(url: string): boolean {
  try {
    return new URL(url).protocol === "https:";
  } catch {
    return false;
  }
}

/** An address from a manifest: a link when it is https, otherwise plain text. */
function ExternalLink({ url, label, testId }: { url: string; label?: string; testId?: string }) {
  if (!isHttps(url))
    return (
      <span className="mono" data-testid={testId}>
        {url}
      </span>
    );
  return (
    <a
      href={url}
      className="int-link"
      data-testid={testId}
      onClick={(e) => {
        e.preventDefault();
        runCommand(commands.openUrl(url));
      }}
    >
      {label ?? url}
    </a>
  );
}

function ReviewBadge({ reviewed, id }: { reviewed: boolean; id: string }) {
  const t = useT();
  return (
    <span className={`skill-badge${reviewed ? " accent" : " warn"}`} data-testid={`integration-reviewed-${id}`}>
      {t(reviewed ? "integrations.settings.reviewed" : "integrations.settings.unreviewed")}
    </span>
  );
}

function Diff({ diff }: { diff: DiffView }) {
  const t = useT();
  const files = (f: string) => t(FILES_LABEL[f] ?? "integrations.settings.files.any");
  const lines: string[] = [];
  if (diff.addedHosts.length)
    lines.push(t("integrations.settings.diff.addedHosts", { list: diff.addedHosts.join(", ") }));
  if (diff.removedHosts.length)
    lines.push(t("integrations.settings.diff.removedHosts", { list: diff.removedHosts.join(", ") }));
  if (diff.files)
    lines.push(t("integrations.settings.diff.files", { before: files(diff.files[0]), after: files(diff.files[1]) }));
  if (diff.addedSecrets.length)
    lines.push(t("integrations.settings.diff.addedSecrets", { list: diff.addedSecrets.join(", ") }));
  if (diff.addedTools.length)
    lines.push(t("integrations.settings.diff.addedTools", { list: diff.addedTools.join(", ") }));
  if (diff.removedTools.length)
    lines.push(t("integrations.settings.diff.removedTools", { list: diff.removedTools.join(", ") }));
  if (diff.serverChanged) lines.push(t("integrations.settings.diff.server"));
  return (
    <div className="int-diff" data-testid="integration-diff">
      <h4>{t("integrations.settings.diffTitle", { from: diff.fromVersion })}</h4>
      {lines.length === 0 ? (
        <p className="muted small">{t("integrations.settings.diff.nothing")}</p>
      ) : (
        <ul className="int-list small">
          {lines.map((l) => (
            <li key={l}>{l}</li>
          ))}
        </ul>
      )}
    </div>
  );
}

/** One declared secret: whether it is set, and a password field to set or clear it (installed integrations only). */
function SecretField({
  id,
  secret,
  installed,
  onSaved,
}: {
  id: string;
  secret: DetailsView["secrets"][number];
  installed: boolean;
  onSaved: (env: string, set: boolean) => void;
}) {
  const t = useT();
  const [value, setValue] = useState("");
  const [note, setNote] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const save = (v: string) =>
    runCommand(
      commands.integrationSetSecret(id, secret.env, v),
      () => {
        setValue("");
        setError(null);
        setNote(
          t(v.trim() ? "integrations.settings.secretSaved" : "integrations.settings.secretCleared", {
            env: secret.env,
          }),
        );
        onSaved(secret.env, !!v.trim());
      },
      (e) => setError(errorText(e)),
    );
  return (
    <li className="int-secret" data-testid={`integration-secret-${secret.env}`}>
      <div>
        {secret.label} <span className="mono">{secret.env}</span>{" "}
        <span className="skill-badge" data-testid={`integration-secret-state-${secret.env}`}>
          {t(secret.set ? "integrations.settings.secretSet" : "integrations.settings.secretNotSet")}
        </span>
      </div>
      {secret.url && (
        <div className="muted small">
          {t("integrations.settings.secretGetIt")} <ExternalLink url={secret.url} />
        </div>
      )}
      {installed ? (
        <div className="skill-actions">
          <input
            type="password"
            autoComplete="off"
            spellCheck={false}
            className="int-input"
            aria-label={secret.label}
            value={value}
            data-testid={`integration-secret-input-${secret.env}`}
            onChange={(e) => setValue(e.target.value)}
          />
          <button
            className="btn"
            disabled={!value.trim()}
            data-testid={`integration-secret-save-${secret.env}`}
            onClick={() => save(value)}
          >
            {t("integrations.settings.secretSave")}
          </button>
          {secret.set && (
            <button className="btn" data-testid={`integration-secret-clear-${secret.env}`} onClick={() => save("")}>
              {t("integrations.settings.secretClear")}
            </button>
          )}
        </div>
      ) : (
        <p className="muted small">{t("integrations.settings.secretAfterInstall")}</p>
      )}
      {note && <p className="muted small">{note}</p>}
      {error && <p className="small key-error">{error}</p>}
    </li>
  );
}

function Details({
  details,
  view,
  onClose,
  onInstalled,
  onSecret,
  onRemoved,
}: {
  details: DetailsView;
  view: IntegrationsView;
  onClose: () => void;
  onInstalled: (row: InstalledRow, update: boolean) => void;
  onSecret: (env: string, set: boolean) => void;
  onRemoved: (row: Pick<InstalledRow, "id" | "name">, outcome: RemoveOutcome) => void;
}) {
  const t = useT();
  const e = details.entry;
  const [confirm, setConfirm] = useState<{ skillsOnly: boolean } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  // A block body: newer engines return a promise from scrollIntoView, which an effect must not return.
  useEffect(() => {
    ref.current?.scrollIntoView?.({ block: "nearest" });
  }, [e.id]);

  const hasServer = details.serverKind !== null;
  const skillsOnly = hasServer && details.serverUnavailable !== null;
  const canInstall = !skillsOnly || details.skills.length > 0;
  // A revoked integration is offered neither install nor update: its reason and Remove instead.
  const revoked = details.installed?.revoked ?? view.installed.find((i) => i.id === e.id)?.revoked ?? null;
  const update = details.installed !== null && details.diff !== null && revoked === null;
  const [removing, setRemoving] = useState(false);
  const remove = () =>
    runCommand(
      commands.integrationRemove(e.id),
      (outcome) => onRemoved({ id: e.id, name: details.installed?.name ?? e.name }, outcome),
      (err) => setError(errorText(err)),
    );
  const agents = view.agents.filter((a) => a.available).map((a) => a.name);
  const install = () => {
    if (!confirm) return;
    setBusy(true);
    setError(null);
    runCommand(
      commands.integrationInstall(e.id, e.manifestSha256, confirm.skillsOnly).finally(() => setBusy(false)),
      (row) => onInstalled(row, update),
      (err) => setError(errorText(err)),
    );
  };
  const list = (xs: string[]) => (xs.length ? xs.join(", ") : t("integrations.settings.none"));

  return (
    <div className="skill-review int-details" ref={ref} data-testid={`integration-details-${e.id}`}>
      <h4>{t("integrations.settings.detailsTitle", { name: e.name, version: e.version })}</h4>
      <p className="small">{e.description}</p>
      <dl className="int-facts small">
        <dt>{t("integrations.settings.publisher")}</dt>
        <dd data-testid="integration-publisher">
          {e.publisherUrl && isHttps(e.publisherUrl) ? (
            <ExternalLink url={e.publisherUrl} label={e.publisher} />
          ) : (
            <>
              {e.publisher}
              {e.publisherUrl && (
                <>
                  {" "}
                  <ExternalLink url={e.publisherUrl} />
                </>
              )}
            </>
          )}
        </dd>
        <dt>{t("integrations.settings.licence")}</dt>
        <dd>{e.licence}</dd>
        <dt>{t("integrations.settings.homepage")}</dt>
        <dd>
          <ExternalLink url={e.homepage} testId="integration-homepage" />
        </dd>
        <dt>{t("integrations.settings.skillsHead")}</dt>
        <dd data-testid="integration-skills">{list(details.skills.map(skillName))}</dd>
        <dt>{t("integrations.settings.toolsHead")}</dt>
        <dd data-testid="integration-tools">
          {details.tools.length === 0
            ? t("integrations.settings.none")
            : details.tools.map((tool, i) => (
                <span key={tool}>
                  {i > 0 && ", "}
                  <span className="mono">{tool}</span>
                  {details.asksAlways.includes(tool) && (
                    <span className="muted"> ({t("integrations.settings.asksAlwaysMark")})</span>
                  )}
                </span>
              ))}
        </dd>
        {hasServer && (
          <>
            <dt>{t("integrations.settings.network")}</dt>
            <dd data-testid="integration-network">{list(details.network)}</dd>
            <dt>{t("integrations.settings.files")}</dt>
            <dd data-testid="integration-files">{t(FILES_LABEL[details.files] ?? "integrations.settings.files.any")}</dd>
            <dt>{t("integrations.settings.agentsHead")}</dt>
            <dd data-testid="integration-agents">
              {t("integrations.settings.agentsText", {
                agents: agents.length ? agents.join(", ") : t("integrations.settings.agentsNone"),
              })}
            </dd>
          </>
        )}
      </dl>
      <p className={`small${e.reviewed ? " muted" : " warn"}`} data-testid="integration-review-state">
        {t(e.reviewed ? "integrations.settings.reviewedYes" : "integrations.settings.reviewedNo")}
      </p>
      {hasServer && (
        <p className="muted small" data-testid="integration-server">
          {t(details.serverKind === "node" ? "integrations.settings.server.node" : "integrations.settings.server.download")}
        </p>
      )}
      {details.serverUnavailable && (
        <p className="small warn" data-testid="integration-server-unavailable">
          {t("integrations.settings.serverUnavailable", { reason: details.serverUnavailable })}{" "}
          {details.serverKind === "node" && !view.nodeFound && (
            <ExternalLink url={NODE_URL} label={t("integrations.settings.getNode")} testId="integration-get-node" />
          )}
        </p>
      )}
      {details.secrets.length > 0 && (
        <>
          <h4>{t("integrations.settings.secretsHead")}</h4>
          <ul className="int-list">
            {details.secrets.map((s) => (
              <SecretField
                key={s.env}
                id={e.id}
                secret={s}
                installed={details.installed !== null}
                onSaved={onSecret}
              />
            ))}
          </ul>
          {onWindows() && (
            <p className="muted small" data-testid="int-secrets-windows">
              {t("integrations.settings.secretsWindows")}
            </p>
          )}
        </>
      )}
      {revoked !== null && (
        <p className="small warn" data-testid="integration-details-revoked">
          {t("integrations.settings.revoked", { reason: revoked })}
        </p>
      )}
      {details.diff && revoked === null && <Diff diff={details.diff} />}
      {error && (
        <p className="small key-error" data-testid="integration-details-error">
          {error}
        </p>
      )}
      {removing && (
        <div className="skill-update" data-testid="integration-details-remove-confirm">
          <p className="small">{t("integrations.settings.removeConfirm", { name: e.name })}</p>
          <div className="skill-actions">
            <button className="btn primary warn" data-testid="integration-details-remove-yes" onClick={remove}>
              {t("integrations.settings.removeYes")}
            </button>
            <button className="btn" onClick={() => setRemoving(false)}>
              {t("integrations.settings.cancel")}
            </button>
          </div>
        </div>
      )}
      {confirm ? (
        <div className="skill-update int-confirm" data-testid="integration-confirm">
          <strong className="small">
            {t(update ? "integrations.settings.confirmUpdate" : "integrations.settings.confirmInstall", {
              name: e.name,
              version: e.version,
            })}
          </strong>
          {!e.reviewed && (
            <p className="small warn" data-testid="integration-warn-unreviewed">
              {t("integrations.settings.warnUnreviewed", { publisher: e.publisher })}
            </p>
          )}
          {((hasServer && !confirm.skillsOnly) || !e.reviewed) && (
            <p className="small warn" data-testid="integration-warn-server">
              {t("integrations.settings.warnServer")}
            </p>
          )}
          {confirm.skillsOnly && <p className="muted small">{t("integrations.settings.confirmSkillsOnly")}</p>}
          <p className="muted small">{t("integrations.settings.confirmCheck")}</p>
          <div className="skill-actions">
            <button className="btn primary" disabled={busy} data-testid="integration-confirm-yes" onClick={install}>
              {t(update ? "integrations.settings.confirmUpdateBtn" : "integrations.settings.confirm")}
            </button>
            <button className="btn" data-testid="integration-confirm-cancel" onClick={() => setConfirm(null)}>
              {t("integrations.settings.cancel")}
            </button>
          </div>
        </div>
      ) : (
        <div className="skill-actions">
          {details.installed === null && revoked === null && canInstall && (
            <button
              className="btn primary"
              data-testid="integration-install"
              onClick={() => setConfirm({ skillsOnly })}
            >
              {t(skillsOnly ? "integrations.settings.installSkillsOnly" : "integrations.settings.install")}
            </button>
          )}
          {update && canInstall && (
            <button
              className="btn primary"
              data-testid="integration-update"
              onClick={() => setConfirm({ skillsOnly })}
            >
              {t("integrations.settings.update", { version: e.version })}
            </button>
          )}
          {details.installed !== null && !update && revoked === null && (
            <span className="muted small">{t("integrations.settings.upToDate")}</span>
          )}
          {revoked !== null && !removing && (
            <button className="btn" data-testid="integration-details-remove" onClick={() => setRemoving(true)}>
              {t("integrations.settings.remove")}
            </button>
          )}
          <button className="btn" data-testid="integration-details-close" onClick={onClose}>
            {t("integrations.settings.close")}
          </button>
        </div>
      )}
    </div>
  );
}

function InstalledCard({
  row,
  agents,
  onChanged,
  onDetails,
  onRemoved,
}: {
  row: InstalledRow;
  agents: AgentRow[];
  onChanged: (row: InstalledRow) => void;
  onDetails: (id: string) => void;
  onRemoved: (row: InstalledRow, outcome: RemoveOutcome) => void;
}) {
  const t = useT();
  const [removing, setRemoving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const fail = (e: AppError) => setError(errorText(e));
  const ok = (r: InstalledRow) => {
    setError(null);
    onChanged(r);
  };
  const runnable = row.hasServer && row.enabled && !row.revoked;
  const shownAgents = agents.filter((a) => a.available || row.connected.includes(a.id));
  return (
    <li className="gen-job int-card" data-testid={`integration-${row.id}`}>
      <div className="gen-job-text">
        <span className="int-name">{row.name}</span>
        <span className="muted small">
          {t("integrations.settings.by", { version: row.version, publisher: row.publisher })}
        </span>
        <span className="muted small">{row.description}</span>
        <span className="skill-badges">
          <ReviewBadge reviewed={row.reviewed} id={row.id} />
          {row.revoked && <span className="skill-badge warn">{t("integrations.settings.revokedBadge")}</span>}
          {!row.enabled && !row.revoked && <span className="skill-badge">{t("integrations.settings.off")}</span>}
          {!row.hasServer && <span className="skill-badge">{t("integrations.settings.skillsOnly")}</span>}
        </span>
        {row.revoked && (
          <p className="small warn" data-testid={`integration-revoked-${row.id}`}>
            {t("integrations.settings.revoked", { reason: row.revoked })}
          </p>
        )}
        {row.skills.length > 0 && (
          <span className="muted small">{t("integrations.settings.skills", { list: row.skills.join(", ") })}</span>
        )}
        {row.hasServer && row.tools.length > 0 && (
          <span className="muted small">{t("integrations.settings.tools", { list: row.tools.join(", ") })}</span>
        )}
        {row.hasServer && row.asksAlways.length > 0 && (
          <span className="muted small">
            {t("integrations.settings.asksAlways", { list: row.asksAlways.join(", ") })}
          </span>
        )}
        {!row.revoked && (
          <label className="gen-check">
            <input
              type="checkbox"
              checked={row.enabled}
              data-testid={`integration-enabled-${row.id}`}
              onChange={(e) => runCommand(commands.integrationSetEnabled(row.id, e.target.checked), ok, fail)}
            />{" "}
            {t(row.hasServer ? "integrations.settings.enabled" : "integrations.settings.enabledSkills")}
          </label>
        )}
        {row.reviewed && row.hasServer && !row.revoked && (
          <>
            <label className="gen-check">
              <input
                type="checkbox"
                checked={row.dontAsk}
                data-testid={`integration-dontask-${row.id}`}
                onChange={(e) => runCommand(commands.integrationSetDontAsk(row.id, e.target.checked), ok, fail)}
              />{" "}
              {t("integrations.settings.dontAsk")}
            </label>
            <p className="muted small">{t("integrations.settings.dontAskNote")}</p>
          </>
        )}
        {row.hasServer && !row.revoked && (
          <div className="int-agents" data-testid={`integration-agents-${row.id}`}>
            <span className="muted small">{t("integrations.settings.connectTitle")}</span>
            {shownAgents.length === 0 ? (
              <span className="muted small">{t("integrations.settings.noAgents")}</span>
            ) : (
              <div className="skill-actions">
                {shownAgents.map((a) => {
                  const on = row.connected.includes(a.id);
                  return (
                    <button
                      key={a.id}
                      className="btn"
                      disabled={!on && !runnable}
                      data-testid={`integration-connect-${row.id}-${a.id}`}
                      onClick={() => runCommand(commands.integrationConnect(row.id, a.id, !on), ok, fail)}
                    >
                      {t(on ? "integrations.settings.disconnect" : "integrations.settings.connect", { agent: a.name })}
                    </button>
                  );
                })}
              </div>
            )}
          </div>
        )}
        {error && (
          <p className="small key-error" data-testid={`integration-error-${row.id}`}>
            {error}
          </p>
        )}
        {removing && (
          <div className="skill-update" data-testid={`integration-remove-confirm-${row.id}`}>
            <p className="small">{t("integrations.settings.removeConfirm", { name: row.name })}</p>
            <div className="skill-actions">
              <button
                className="btn primary warn"
                data-testid={`integration-remove-yes-${row.id}`}
                onClick={() =>
                  runCommand(
                    commands.integrationRemove(row.id),
                    (outcome) => {
                      setRemoving(false);
                      onRemoved(row, outcome);
                    },
                    fail,
                  )
                }
              >
                {t("integrations.settings.removeYes")}
              </button>
              <button className="btn" onClick={() => setRemoving(false)}>
                {t("integrations.settings.cancel")}
              </button>
            </div>
          </div>
        )}
        <div className="skill-actions">
          <button className="btn" data-testid={`integration-open-${row.id}`} onClick={() => onDetails(row.id)}>
            {t("integrations.settings.details")}
          </button>
          {!removing && (
            <button className="btn" data-testid={`integration-remove-${row.id}`} onClick={() => setRemoving(true)}>
              {t("integrations.settings.remove")}
            </button>
          )}
        </div>
      </div>
    </li>
  );
}

function RemovedNote({ name, outcome }: { name: string; outcome: RemoveOutcome }) {
  const t = useT();
  return (
    <div className="small" data-testid="integration-remove-outcome">
      <p>{t("integrations.settings.removed", { name })}</p>
      {outcome.removedSkills.length > 0 && (
        <p className="muted">{t("integrations.settings.removedSkills", { list: outcome.removedSkills.join(", ") })}</p>
      )}
      {outcome.keptSkills.length > 0 && (
        <p>{t("integrations.settings.keptSkills", { list: outcome.keptSkills.join(", ") })}</p>
      )}
      {outcome.notDisconnected.length > 0 && (
        <p className="small warn">
          {t("integrations.settings.notDisconnected", { list: outcome.notDisconnected.join("; ") })}
        </p>
      )}
    </div>
  );
}

function matches(e: EntryRow, query: string, kind: Kind): boolean {
  if (kind !== "all" && e.kind !== kind) return false;
  const q = query.trim().toLowerCase();
  return !q || [e.name, e.publisher, e.description, e.id].some((x) => x.toLowerCase().includes(q));
}

function RegistryAddress({ view, onSaved }: { view: IntegrationsView; onSaved: () => void }) {
  const t = useT();
  const [url, setUrl] = useState(view.registrySetting);
  const [note, setNote] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const save = () =>
    runCommand(
      commands.integrationsSetRegistry(url.trim()),
      () => {
        setError(null);
        setNote(t("integrations.settings.registrySaved", { url: url.trim() || view.defaultRegistry }));
        onSaved();
      },
      (e) => setError(errorText(e)),
    );
  return (
    <div data-testid="integrations-registry-address">
      <h4>{t("integrations.settings.registryHead")}</h4>
      <p className="muted small">{t("integrations.settings.registryHint")}</p>
      <div className="skill-actions">
        <input
          className="int-input"
          value={url}
          placeholder={view.defaultRegistry}
          aria-label={t("integrations.settings.registryHead")}
          spellCheck={false}
          data-testid="integrations-registry-url"
          onChange={(e) => setUrl(e.target.value)}
        />
        <button className="btn" data-testid="integrations-registry-save" onClick={save}>
          {t("integrations.settings.registrySave")}
        </button>
      </div>
      {note && (
        <p className="muted small" data-testid="integrations-registry-note">
          {note}
        </p>
      )}
      {error && (
        <p className="small key-error" data-testid="integrations-registry-error">
          {error}
        </p>
      )}
    </div>
  );
}

export function IntegrationsSection({ onError }: { onError: ErrorSink }) {
  const t = useT();
  const [view, setView] = useState<IntegrationsView | null>(null);
  const [registry, setRegistry] = useState<RegistryView | null>(null);
  const [fetching, setFetching] = useState(false);
  const [offline, setOffline] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [kind, setKind] = useState<Kind>("all");
  const [details, setDetails] = useState<DetailsView | null>(null);
  const [detailsError, setDetailsError] = useState<string | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [removed, setRemoved] = useState<{ name: string; outcome: RemoveOutcome } | null>(null);

  // The installed list, the address, Node.js and the agents: no request to the registry.
  const refresh = useCallback(() => runCommand(commands.integrationsView(), setView, onError), [onError]);
  useEffect(refresh, [refresh]);

  // The registry's list is read when the person opens this section (and on Refresh / Try again), never at start or in
  // the background (spec "The registry is read only on request"). Once per opening, also under React's StrictMode.
  const browse = useCallback(() => {
    setFetching(true);
    setOffline(null);
    runCommand(
      commands.integrationsRegistry().finally(() => setFetching(false)),
      (r) => {
        setRegistry(r);
        // Revocations the registry just applied turned installed integrations off.
        if (r.revokedNow.length) refresh();
      },
      (e) => {
        setRegistry(null);
        setOffline(errorText(e));
      },
    );
  }, [refresh]);
  const opened = useRef(false);
  useEffect(() => {
    if (opened.current) return;
    opened.current = true;
    browse();
  }, [browse]);
  const openDetails = (id: string) => {
    setDetailsError(null);
    runCommand(commands.integrationDetails(id), setDetails, (e) => {
      setDetails(null);
      setDetailsError(errorText(e));
    });
  };
  const changed = (row: InstalledRow) =>
    setView((v) => v && { ...v, installed: v.installed.map((i) => (i.id === row.id ? row : i)) });
  const installed = (row: InstalledRow, update: boolean) => {
    setDetails(null);
    setRemoved(null);
    setMessage(
      t(update ? "integrations.settings.didUpdate" : "integrations.settings.didInstall", {
        name: row.name,
        version: row.version,
      }),
    );
    setRegistry(
      (r) =>
        r && {
          ...r,
          entries: r.entries.map((e) =>
            e.id === row.id ? { ...e, installedVersion: row.version, updateAvailable: false } : e,
          ),
        },
    );
    refresh();
  };
  const onRemoved = (row: Pick<InstalledRow, "id" | "name">, outcome: RemoveOutcome) => {
    setMessage(null);
    setRemoved({ name: row.name, outcome });
    if (details?.entry.id === row.id) setDetails(null);
    setRegistry(
      (r) =>
        r && {
          ...r,
          entries: r.entries.map((e) =>
            e.id === row.id ? { ...e, installedVersion: null, updateAvailable: false } : e,
          ),
        },
    );
    refresh();
  };
  const secretSaved = (env: string, set: boolean) =>
    setDetails((d) => d && { ...d, secrets: d.secrets.map((s) => (s.env === env ? { ...s, set } : s)) });

  if (!view) return <p className="muted small">{t("integrations.settings.loading")}</p>;
  const shown = (registry?.entries ?? []).filter((e) => matches(e, query, kind));

  return (
    <div className="int-section" data-testid="integrations-section">
      <p className="muted small">{t("integrations.settings.intro")}</p>
      {message && (
        <p className="small" data-testid="integrations-message">
          {message}
        </p>
      )}
      {removed && <RemovedNote name={removed.name} outcome={removed.outcome} />}

      <h4>{t("integrations.settings.installedHead")}</h4>
      {view.installed.length === 0 ? (
        <p className="muted small" data-testid="integrations-none">
          {t("integrations.settings.noneInstalled")}
        </p>
      ) : (
        <ul className="gen-jobs" data-testid="integrations-installed">
          {view.installed.map((row) => (
            <InstalledCard
              key={row.id}
              row={row}
              agents={view.agents}
              onChanged={changed}
              onDetails={openDetails}
              onRemoved={onRemoved}
            />
          ))}
        </ul>
      )}

      {detailsError && (
        <p className="small key-error" data-testid="integrations-details-error">
          {detailsError}
        </p>
      )}
      {details && (
        <Details
          key={details.entry.id + details.entry.manifestSha256}
          details={details}
          view={view}
          onClose={() => setDetails(null)}
          onInstalled={installed}
          onSecret={secretSaved}
          onRemoved={onRemoved}
        />
      )}

      <h4>{t("integrations.settings.browseHead")}</h4>
      <p className="muted small">{t("integrations.settings.browseHint")}</p>
      <div className="skill-actions">
        <button className="btn" data-testid="integrations-browse" disabled={fetching} onClick={browse}>
          {t(offline ? "integrations.settings.tryAgain" : "integrations.settings.refresh")}
        </button>
        {fetching && <span className="muted small">{t("integrations.settings.fetching")}</span>}
      </div>
      {offline && (
        <p className="small warn" data-testid="integrations-offline">
          {t("integrations.settings.offline", { reason: offline })}
        </p>
      )}
      {registry && (
        <div className="int-browse" data-testid="integrations-browse-list">
          <p className="muted small">
            {t("integrations.settings.from")} <span className="mono">{registry.url}</span>
          </p>
          {registry.legacy && (
            <p className="small" data-testid="integrations-legacy">
              {t("integrations.settings.legacy")}
            </p>
          )}
          {registry.revokedNow.map((r) => (
            <p key={r} className="small warn" data-testid="integrations-revoked-now">
              {t("integrations.settings.revokedNow", { what: r })}
            </p>
          ))}
          {registry.skipped.length > 0 && (
            <details className="small" data-testid="integrations-skipped">
              <summary>{t("integrations.settings.skipped")}</summary>
              <ul className="int-list">
                {registry.skipped.map((s) => (
                  <li key={s}>{s}</li>
                ))}
              </ul>
            </details>
          )}
          <div className="int-filters">
            <input
              type="search"
              className="int-input"
              value={query}
              placeholder={t("integrations.settings.searchPlaceholder")}
              aria-label={t("integrations.settings.searchPlaceholder")}
              data-testid="integrations-search"
              onChange={(e) => setQuery(e.target.value)}
            />
            <select
              value={kind}
              aria-label={t("integrations.settings.kind")}
              data-testid="integrations-kind"
              onChange={(e) => setKind(e.target.value as Kind)}
            >
              {(["all", "skills", "tools", "skillsAndTools"] as const).map((k) => (
                <option key={k} value={k}>
                  {t(KIND_LABEL[k])}
                </option>
              ))}
            </select>
          </div>
          {shown.length === 0 && <p className="muted small">{t("integrations.settings.noMatch")}</p>}
          <ul className="gen-jobs" data-testid="integrations-entries">
            {shown.map((e) => (
              <li key={e.id} className="gen-job int-card" data-testid={`integration-entry-${e.id}`}>
                <div className="gen-job-text">
                  <span className="int-name">{e.name}</span>
                  <span className="muted small">
                    {t("integrations.settings.by", { version: e.version, publisher: e.publisher })}
                  </span>
                  <span className="muted small">{e.description}</span>
                  <span className="skill-badges">
                    <ReviewBadge reviewed={e.reviewed} id={`entry-${e.id}`} />
                    <span className="skill-badge">{t(KIND_LABEL[e.kind] ?? "integrations.settings.kind.skills")}</span>
                    {e.installedVersion && (
                      <span className="skill-badge">
                        {t("integrations.settings.isInstalled", { version: e.installedVersion })}
                      </span>
                    )}
                    {e.updateAvailable && !view.installed.some((i) => i.id === e.id && i.revoked) && (
                      <span className="skill-badge accent">{t("integrations.settings.updateAvailable")}</span>
                    )}
                  </span>
                </div>
                <button className="btn" data-testid={`integration-details-${e.id}-open`} onClick={() => openDetails(e.id)}>
                  {t("integrations.settings.details")}
                </button>
              </li>
            ))}
          </ul>
        </div>
      )}

      <RegistryAddress
        view={view}
        onSaved={() => {
          setRegistry(null);
          setOffline(null);
          refresh();
        }}
      />
    </div>
  );
}
