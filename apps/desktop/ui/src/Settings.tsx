// Settings (change 13): library, API keys (every provider in one place), agents and the command line, shortcuts,
// privacy. Keys go to the system credential store through the core; nothing here is stored in plain files.

import { useEffect, useRef, useState } from "react";
import type {
  CliStatus_Serialize,
  LibraryChoice_Serialize,
  AgentLimits_Serialize,
  AgentStatus_Serialize,
  AppError,
  AppInfo_Serialize,
  CompositingStatus_Serialize,
  CrashReport,
  KeyCheck,
  UpdateInfo_Serialize as UpdateInfo,
} from "./bindings";
import { AgentsSection } from "./agents/AgentsSection";
import { AssistantPicker } from "./agents/AssistantPicker";
import { ClaudeSignInNote } from "./agents/ClaudeSignInNote";
import { ConnectorsSection } from "./agents/ConnectorsSection";
import { SkillsSection } from "./skills/SkillsSection";
import { StoragePane } from "./storage/StoragePane";
import { ActivitySettings } from "./settings/ActivitySettings";
import { SpendCapField } from "./spend/SpendCard";
import { CatalogSettings } from "./settings/CatalogSettings";
import { RemoveKeyConfirm } from "./settings/RemoveKeyConfirm";
import { commands } from "./bridge";
import { AssistantDataList } from "./ChatPanel";
import { copyText } from "./clipboard";
import { type Catalog, KeyEntry, loadCatalog } from "./Generate";
import { Icon } from "./icons";
import { fire, logError, runCommand } from "./notify";
import { updatePreferences, usePreferences } from "./prefs/store";
import { ShortcutsSettings } from "./keymap/ShortcutsSettings";
import { GeneralSettings } from "./prefs/GeneralSettings";
import { AppearanceSettings } from "./theme/AppearanceSettings";
import { type MessageKey, useT } from "./i18n";
import { tRich } from "./i18n/rich";

const SECTIONS = [
  { id: "general", label: "settings.general" },
  { id: "library", label: "settings.section.library" },
  { id: "keys", label: "settings.section.keys" },
  { id: "generation", label: "settings.section.generation" },
  { id: "assistant", label: "settings.section.assistant" },
  { id: "agents", label: "settings.section.agents" },
  { id: "skills", label: "settings.section.skills" },
  { id: "shortcuts", label: "settings.shortcuts" },
  { id: "appearance", label: "settings.appearance" },
  { id: "storage", label: "settings.section.storage" },
  { id: "activity", label: "activity.title" },
  { id: "rendering", label: "settings.section.rendering" },
  { id: "privacy", label: "settings.section.privacy" },
  { id: "about", label: "settings.section.about" },
] as const satisfies readonly { id: string; label: MessageKey }[];
type Section = (typeof SECTIONS)[number]["id"];
export type SettingsSection = Section;

function Copyable({ text }: { text: string }) {
  const t = useT();
  const [done, setDone] = useState(false);
  return (
    <div className="set-code">
      <code>{text}</code>
      <button
        className="btn"
        aria-label={done ? t("settings.copied") : t("settings.copy.label", { text })}
        onClick={() => {
          fire(
            copyText(text).then(() => {
              setDone(true);
              setTimeout(() => setDone(false), 1500);
            }),
          );
        }}
      >
        {done ? t("settings.copied") : t("settings.copy")}
      </button>
    </div>
  );
}

/** A dollar amount typed in a box: empty is "no cap"; anything else must be a positive number. */
export function parseCap(text: string): number | null | "invalid" {
  const t = text.trim().replace(/^\$/, "");
  if (!t) return null;
  const n = Number(t);
  return Number.isFinite(n) && n > 0 ? n : "invalid";
}

function LimitsForm({
  limits,
  onSaved,
  onError,
}: {
  limits: AgentLimits_Serialize;
  onSaved: (s: AgentStatus_Serialize) => void;
  onError: (e: AppError) => void;
}) {
  const t = useT();
  const money = (v: number | null) => (v == null ? "" : v.toFixed(2));
  const [turnCap, setTurnCap] = useState(money(limits.turnCapUsd));
  const [monthCap, setMonthCap] = useState(money(limits.projectMonthCapUsd));
  const [requests, setRequests] = useState(String(limits.maxRequests));
  const [minutes, setMinutes] = useState(String(limits.maxMinutes));
  const [problem, setProblem] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  const save = () => {
    const turn = parseCap(turnCap);
    const m = parseCap(monthCap);
    const r = Number(requests);
    const mins = Number(minutes);
    if (turn === "invalid" || m === "invalid")
      return setProblem(t("settings.limits.capInvalid"));
    if (!Number.isInteger(r) || r < 1 || !Number.isInteger(mins) || mins < 1)
      return setProblem(t("settings.limits.wholeNumbers"));
    setProblem(null);
    runCommand(
      commands.agentSetLimits({
        turnCapUsd: turn,
        projectMonthCapUsd: m,
        maxRequests: r,
        maxMinutes: mins,
      }),
      (s) => {
        setSaved(true);
        onSaved(s);
      },
      (e) => {
        setProblem(e.message);
        onError(e);
      },
    );
  };
  const field = (
    label: string,
    hint: string,
    value: string,
    set: (v: string) => void,
    id: string,
    placeholder?: string,
  ) => (
    <>
      <label htmlFor={id}>
        {label}
        <br />
        <span className="muted small">{hint}</span>
      </label>
      <input
        id={id}
        value={value}
        placeholder={placeholder}
        inputMode="decimal"
        data-testid={id}
        onChange={(e) => {
          set(e.target.value);
          setSaved(false);
        }}
        onKeyDown={(e) => {
          if (e.key === "Enter") save();
        }}
      />
    </>
  );
  return (
    <div data-testid="assistant-limits">
      <div className="limits-grid">
        {field(
          t("settings.limits.turnCap"),
          t("settings.limits.turnCap.hint"),
          turnCap,
          setTurnCap,
          "limit-turn-cap",
          t("settings.limits.noCap"),
        )}
        {field(
          t("settings.limits.monthCap"),
          t("settings.limits.monthCap.hint"),
          monthCap,
          setMonthCap,
          "limit-month-cap",
          t("settings.limits.noCap"),
        )}
        {field(
          t("settings.limits.requests"),
          t("settings.limits.requests.hint"),
          requests,
          setRequests,
          "limit-requests",
        )}
        {field(
          t("settings.limits.minutes"),
          t("settings.limits.minutes.hint"),
          minutes,
          setMinutes,
          "limit-minutes",
        )}
      </div>
      {problem && (
        <p className="key-error" role="alert">
          {problem}
        </p>
      )}
      <button className="btn" onClick={save} data-testid="limits-save">
        {saved ? t("settings.saved") : t("settings.limits.save")}
      </button>
    </div>
  );
}

/** Settings → Shortcuts: the keymap (presets, rebinding, keymap files). */
function ShortcutsSection() {
  return <ShortcutsSettings />;
}

/** Settings → Rendering: whether the GPU composites preview, colour tools and export, and which backend is active. */
function RenderingSection({ onError }: { onError: (e: AppError) => void }) {
  const t = useT();
  const [status, setStatus] = useState<CompositingStatus_Serialize | null>(
    null,
  );
  useEffect(() => {
    runCommand(commands.compositingStatus(), setStatus, onError);
  }, [onError]);
  return (
    <section>
      <h3>{t("settings.section.rendering")}</h3>
      <label className="gen-check">
        <input
          type="checkbox"
          data-testid="gpu-compositing"
          checked={status?.gpuEnabled ?? true}
          disabled={!status}
          onChange={(e) =>
            runCommand(
              commands.setGpuCompositing(e.target.checked),
              setStatus,
              onError,
            )
          }
        />
        {t("settings.rendering.gpu")}
      </label>
      <p className="muted" data-testid="compositing-status">
        {!status
          ? t("settings.rendering.checking")
          : status.backend === "gpu"
            ? status.adapter
              ? t("settings.rendering.gpuActiveOn", { adapter: status.adapter })
              : t("settings.rendering.gpuActive")
            : status.backend === "starting"
              ? t("settings.rendering.checking")
              : t("settings.rendering.cpuActive", { reason: status.reason })}
      </p>
      <p className="muted small">{t("settings.rendering.note")}</p>
    </section>
  );
}

export function Settings({
  onError,
  initialSection = "library",
  onLibraryChanged,
}: {
  onError: (e: AppError) => void;
  /** The library folder changed (the project list is another one now). */
  onLibraryChanged?: () => void;
  /** The section shown first (Help → Keyboard shortcuts opens on Shortcuts). */
  initialSection?: Section;
}) {
  const t = useT();
  const [section, setSection] = useState<Section>(initialSection);
  const [info, setInfo] = useState<AppInfo_Serialize | null>(null);
  const [library, setLibrary] = useState<LibraryChoice_Serialize | null>(null);
  const [cli, setCli] = useState<CliStatus_Serialize | null>(null);
  useEffect(() => {
    runCommand(commands.cliStatus(), setCli, onError);
  }, [onError]);
  const [libraryNote, setLibraryNote] = useState<string | null>(null);
  useEffect(() => {
    runCommand(commands.libraryChoice(), setLibrary, onError);
  }, [onError]);
  const switchLibrary = (path: string | null) =>
    runCommand(
      commands.setLibrary(path),
      (c) => {
        setLibrary(c);
        setLibraryNote(
          path ? t("settings.library.newFolder") : t("settings.library.backToDefault"),
        );
        onLibraryChanged?.();
      },
      onError,
    );
  const chooseLibrary = () =>
    runCommand(
      commands.chooseLibraryFolder(),
      (path) => {
        if (path) switchLibrary(path);
      },
      onError,
    );
  const [catalog, setCatalog] = useState<Catalog>({ models: [], keys: [] });
  const [agent, setAgent] = useState<AgentStatus_Serialize | null>(null);
  const [agentKey, setAgentKey] = useState("");
  const [keyCheck, setKeyCheck] = useState<KeyCheck | "checking" | null>(
    null,
  );
  const [removingAgentKey, setRemovingAgentKey] = useState(false);
  // Save disables itself (the field empties) and Remove goes with the key: the focus comes back to the field.
  const agentKeyField = useRef<HTMLInputElement>(null);
  const [reports, setReports] = useState<CrashReport[]>([]);
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  const [checking, setChecking] = useState(false);
  const crash = usePreferences().crashReports;

  useEffect(() => {
    runCommand(commands.appInfo(), setInfo, onError);
    fire(loadCatalog().then(setCatalog), onError);
    runCommand(commands.agentStatus(), setAgent, onError);
    fire(
      commands.crashReports().then((r) => {
        setReports(r);
        if (r.some((x) => !x.seen))
          runCommand(commands.markCrashReportsSeen(), undefined, logError);
      }),
      onError,
    );
  }, [onError]);

  /** Who answers in the chat, the same choice as in the welcome and in the chat's own menu. */
  const chooseAssistant = (assistant: string | null) =>
    runCommand(
      commands.onboardingUpdate({ kind: "setAssistant", assistant }),
      () => runCommand(commands.agentStatus(), setAgent, onError),
      onError,
    );

  /** Tries the saved key with a real (free) request. */
  const testAgentKey = () => {
    setKeyCheck("checking");
    runCommand(commands.agentCheckKey(), setKeyCheck, (e) => {
      setKeyCheck(null);
      onError(e);
    });
  };

  const saveAgentKey = async () => {
    const r = await commands.agentSetKey(agentKey);
    if (r.status === "error") return onError(r.error);
    setAgentKey("");
    agentKeyField.current?.focus();
    setAgent(r.data);
    testAgentKey();
  };

  return (
    <div className="settings" data-testid="settings">
      <nav className="set-nav" aria-label={t("settings.nav.label")}>
        {SECTIONS.map((s) => (
          <button
            key={s.id}
            className={`nav-item${section === s.id ? " active" : ""}`}
            aria-current={section === s.id ? "page" : undefined}
            onClick={() => setSection(s.id)}
            data-testid={`set-${s.id}`}
          >
            {t(s.label)}
          </button>
        ))}
      </nav>
      <div className="set-body">
        {section === "library" && (
          <section>
            <h3>{t("settings.section.library")}</h3>
            <p className="muted">{t("settings.library.intro")}</p>
            <div className="set-row">
              <span className="mono" data-testid="library-dir">
                {library?.libraryDir ?? info?.libraryDir ?? "…"}
              </span>
              {library?.libraryDir && (
                <button
                  className="btn"
                  onClick={() =>
                    runCommand(
                      commands.revealPath(library.libraryDir!),
                      undefined,
                      onError,
                    )
                  }
                >
                  {t("settings.showInFolder")}
                </button>
              )}
            </div>
            {library?.fromEnv ? (
              <p className="muted small" data-testid="library-env">
                {tRich("settings.library.env", {
                  variable: <span className="mono">OVE_LIBRARY</span>,
                })}
              </p>
            ) : (
              <div className="set-row">
                <button
                  className="btn"
                  data-testid="library-choose"
                  onClick={chooseLibrary}
                >
                  {t("settings.library.choose")}
                </button>
                {library && !library.isDefault && (
                  <button
                    className="btn"
                    data-testid="library-default"
                    onClick={() => switchLibrary(null)}
                  >
                    {t("settings.library.useDefault")}
                  </button>
                )}
              </div>
            )}
            {libraryNote && (
              <p className="muted small" role="status" data-testid="library-note">
                {libraryNote}
              </p>
            )}
            <p className="muted small">{t("settings.library.note")}</p>
          </section>
        )}
        {section === "keys" && (
          <section>
            <h3>{t("settings.section.keys")}</h3>
            <p className="muted">{t("settings.keys.intro")}</p>
            <div className="gen-key" data-testid="key-anthropic">
              <div className="gen-key-head">
                <strong>Anthropic</strong>
                <span className="muted small">{t("settings.keys.anthropic.usedFor")}</span>
                <span className={`badge${agent?.hasKey ? " ok" : ""}`}>
                  {agent?.hasKey ? t("settings.keys.saved") : t("settings.keys.none")}
                </span>
              </div>
              <div className="gen-key-row">
                <input
                  ref={agentKeyField}
                  type="password"
                  placeholder={agent?.hasKey ? t("settings.keys.replace") : "sk-ant-…"}
                  value={agentKey}
                  onChange={(e) => setAgentKey(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && agentKey.trim()) fire(saveAgentKey(), onError);
                  }}
                  aria-label={t("settings.keys.label", { provider: "Anthropic" })}
                />
                <button
                  className="btn"
                  disabled={!agentKey.trim()}
                  onClick={() => fire(saveAgentKey(), onError)}
                >
                  {t("settings.save")}
                </button>
                {agent?.hasKey && (
                  <button
                    className="btn"
                    disabled={keyCheck === "checking"}
                    onClick={testAgentKey}
                    data-testid="agent-key-test"
                  >
                    {t("settings.keys.test")}
                  </button>
                )}
                {agent?.hasKey && agent.keySource === "keychain" && (
                  <button className="btn" onClick={() => setRemovingAgentKey(true)}>
                    {t("settings.remove")}
                  </button>
                )}
              </div>
              {agent?.keySource === "environment" && (
                <p className="muted small" data-testid="agent-key-env">
                  {t("settings.keys.envNote", { name: "ANTHROPIC_API_KEY" })}
                </p>
              )}
              {removingAgentKey && agent?.hasKey && agent.keySource === "keychain" && (
                <RemoveKeyConfirm
                  provider="Anthropic"
                  onRemove={() => {
                    setRemovingAgentKey(false);
                    setKeyCheck(null);
                    runCommand(
                      commands.agentClearKey(),
                      (s) => {
                        agentKeyField.current?.focus();
                        setAgent(s);
                      },
                      onError,
                    );
                  }}
                  onCancel={() => setRemovingAgentKey(false)}
                />
              )}
              {keyCheck && (
                <p
                  className={
                    keyCheck === "checking"
                      ? "muted small"
                      : keyCheck.ok
                        ? "key-ok small"
                        : "key-error small"
                  }
                  role="status"
                  data-testid="agent-key-check"
                >
                  {keyCheck === "checking"
                    ? t("settings.keys.checking")
                    : keyCheck.message}
                </p>
              )}
            </div>
            {catalog.keys.map((k) => (
              <KeyEntry
                key={k.provider}
                status={k}
                onSaved={setCatalog}
                onError={onError}
              />
            ))}
          </section>
        )}
        {section === "generation" && (
          <section>
            <h3>{t("settings.section.generation")}</h3>
            <p className="muted">{t("settings.generation.intro")}</p>
            <p className="muted small" data-testid="generation-data">
              {t("settings.generation.data")}
            </p>
            <KeysPointer
              what="settings.keysPointer.generation"
              has={catalog.keys.some((k) => k.hasKey && k.provider !== "pexels")}
              onOpen={() => setSection("keys")}
            />
            <SpendCapField onError={onError} />
            <CatalogSettings onError={onError} />
          </section>
        )}
        {section === "assistant" && (
          <section>
            <h3>{t("settings.section.assistant")}</h3>
            <p className="muted">{t("settings.assistant.intro")}</p>
            {agent && (
              // Nothing chosen but a key: the built-in assistant answers in the chat.
              <AssistantPicker value={agent.assistant ?? (agent.hasKey ? "api-key" : null)} onChange={chooseAssistant} />
            )}
            <ClaudeSignInNote />
            <AssistantDataList />
            <KeysPointer
              what="settings.keysPointer.anthropic"
              has={!!agent?.hasKey}
              onOpen={() => setSection("keys")}
            />
            <h4>{t("settings.assistant.limits")}</h4>
            <p className="muted small">{t("settings.assistant.limits.note")}</p>
            {agent && (
              <LimitsForm
                limits={agent.limits}
                onSaved={setAgent}
                onError={onError}
              />
            )}
          </section>
        )}
        {section === "agents" && (
          <section>
            <h3>{t("settings.section.agents")}</h3>
            <p className="muted">
              {tRich("settings.agents.intro", { ove: <span className="mono">ove</span> })}
            </p>
            <h4>{t("settings.agents.installed")}</h4>
            <p className="muted small">{t("settings.agents.installed.intro")}</p>
            <AgentsSection onError={onError} />
            <h4>{t("settings.agents.desktop")}</h4>
            <p className="muted small">{t("settings.agents.desktop.intro")}</p>
            <ConnectorsSection onError={onError} />
            <h4>{t("settings.cli.title")}</h4>
            <div className="set-row" data-testid="cli-row">
              <span className="small">
                {cli === null
                  ? "…"
                  : cli.onPath
                    ? t("settings.cli.found", { ove: "ove" })
                    : t("settings.cli.notFound", { ove: "ove" })}
              </span>
              {cli?.canInstall && (
                <button
                  className="btn"
                  data-testid="cli-install"
                  onClick={() =>
                    runCommand(commands.cliInstall(!cli.onPath), setCli, onError)
                  }
                >
                  {cli.onPath
                    ? t("settings.cli.remove", { variable: "PATH" })
                    : t("settings.cli.add", { variable: "PATH" })}
                </button>
              )}
            </div>
            {cli?.instruction && !cli.onPath && (
              <>
                <p className="muted small">{t("settings.cli.runOnce")}</p>
                <Copyable text={cli.instruction} />
              </>
            )}
            <h4>{t("settings.agents.byHand")}</h4>
            <Copyable text="ove skills install" />
            <h4>{t("settings.agents.mcp")}</h4>
            <Copyable text="claude mcp add openvideoeditor -- ove mcp" />
            <Copyable text="codex mcp add openvideoeditor -- ove mcp" />
            <h4>{t("settings.agents.check")}</h4>
            <Copyable text="ove doctor" />
            <p className="muted small">
              {tRich("settings.agents.where", {
                ove: <span className="mono">ove</span>,
                path: <span className="mono">/usr/bin/ove</span>,
                docs: <span className="mono">ove docs agents</span>,
              })}
            </p>
          </section>
        )}
        {section === "skills" && (
          <section>
            <h3>{t("settings.section.skills")}</h3>
            <SkillsSection onError={onError} />
          </section>
        )}
        {section === "general" && <GeneralSettings />}
        {section === "shortcuts" && <ShortcutsSection />}
        {section === "appearance" && <AppearanceSettings />}
        {section === "storage" && <StoragePane onError={onError} />}
        {section === "activity" && <ActivitySettings onError={onError} />}
        {section === "rendering" && <RenderingSection onError={onError} />}
        {section === "privacy" && (
          <section>
            <h3>{t("settings.section.privacy")}</h3>
            <ul className="set-list" data-testid="privacy-list">
              <li>{t("settings.privacy.assistant")}</li>
              <li>{t("settings.privacy.installed")}</li>
              <li>{t("settings.privacy.generation")}</li>
              <li>{t("settings.privacy.stock")}</li>
              <li>{t("settings.privacy.voice")}</li>
              <li>{t("settings.privacy.nothingElse")}</li>
              <li>{t("settings.privacy.keys")}</li>
            </ul>
            <label className="gen-check">
              <input
                type="checkbox"
                checked={crash}
                onChange={(e) =>
                  updatePreferences({ crashReports: e.target.checked })
                }
                data-testid="crash-opt-in"
              />{" "}
              {t("settings.privacy.crashOptIn")}
            </label>
            <p className="muted small">{t("settings.privacy.logs")}</p>
            {/* "…" while the app answers; no row when it has no log folder (the mock, or logging could not start). */}
            {(!info || info.logDir) && (
              <div className="set-row">
                <span className="mono">{info?.logDir ?? "…"}</span>
                {info?.logDir && (
                  <button
                    className="btn"
                    onClick={() =>
                      runCommand(
                        commands.revealPath(info.logDir!),
                        undefined,
                        onError,
                      )
                    }
                  >
                    <Icon name="media" size={14} /> {t("settings.privacy.showLogs")}
                  </button>
                )}
              </div>
            )}
            {reports.length > 0 && (
              <ul className="gen-jobs" data-testid="crash-list">
                {reports.slice(0, 8).map((r) => (
                  <li key={r.path} className="gen-job">
                    <div className="gen-job-text">
                      <span className="gen-job-prompt" title={r.summary || undefined}>
                        {r.summary || t("settings.privacy.problemReport")}
                      </span>
                      <span className="muted small">
                        {new Date(r.at ?? 0).toLocaleString()}
                      </span>
                    </div>
                    {crash && (
                      <button
                        className="btn"
                        onClick={() =>
                          runCommand(
                            commands.readCrashReport(r.path),
                            (text) => fire(copyText(text), onError),
                            onError,
                          )
                        }
                      >
                        {t("settings.copy")}
                      </button>
                    )}
                  </li>
                ))}
              </ul>
            )}
          </section>
        )}
        {section === "about" && (
          <section>
            <h3>{t("settings.section.about")}</h3>
            <p>
              {t("settings.about.version", {
                version: info?.version ?? "",
                os: info?.os ?? "",
                arch: info?.arch ?? "",
              })}
            </p>
            <p className="muted small">{info?.decodeCapabilities}</p>
            <div className="set-row">
              <button
                className="btn"
                disabled={checking}
                onClick={() => {
                  setChecking(true);
                  fire(
                    commands
                      .checkForUpdates()
                      .then((r) => {
                        if (r.status === "error") onError(r.error);
                        else setUpdate(r.data);
                      })
                      .finally(() => setChecking(false)),
                    onError,
                  );
                }}
                data-testid="check-updates"
              >
                {checking ? t("settings.about.checking") : t("settings.about.check")}
              </button>
              {update?.available && update.url && (
                <button
                  className="btn primary"
                  onClick={() =>
                    runCommand(
                      commands.openUrl(update.url!),
                      undefined,
                      onError,
                    )
                  }
                >
                  {t("settings.about.download", { version: update.latest })}
                </button>
              )}
            </div>
            {update && (
              <p className="small" data-testid="update-result">
                {update.available
                  ? t("settings.about.available", { version: update.latest })
                  : (update.message ??
                    t("settings.about.latest", { version: update.current }))}
              </p>
            )}
            {update?.notes && <p className="muted small">{update.notes}</p>}
          </section>
        )}
      </div>
    </div>
  );
}

/** Where a section's keys live now: one line with their state and a button to the API keys page. */
function KeysPointer({
  what,
  has,
  onOpen,
}: {
  what: "settings.keysPointer.generation" | "settings.keysPointer.anthropic";
  has: boolean;
  onOpen: () => void;
}) {
  const t = useT();
  return (
    <div className="set-row" data-testid="keys-pointer">
      <span className="small">{t(what, { state: has ? "saved" : "unset" })}</span>
      <button className="btn" onClick={onOpen} data-testid="open-keys">
        {t("settings.keysPointer.open")}
      </button>
    </div>
  );
}
