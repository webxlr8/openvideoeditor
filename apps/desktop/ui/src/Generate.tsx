// Generate panel (change 14): images, video, voice, music and sound effects with the person's own provider keys.
// The estimate is shown before anything is spent; generating needs a second, explicit confirmation. A pending
// placeholder appears on the timeline at once and is filled when the job finishes.

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { commands, events } from "./bridge";
import type { AppError, KeyCheck } from "./bindings";
import { type MessageKey, t as tr, useT } from "./i18n";
import { tRich } from "./i18n/rich";
import { Icon } from "./icons";
import { fire, reportError, runCommand, unlisten } from "./notify";
import { PanelHint } from "./onboarding/PanelHint";
import type { PanelProps } from "./Panels";
import { RemoveKeyConfirm } from "./settings/RemoveKeyConfirm";

export type GenKind = "image" | "video" | "voice" | "music" | "sfx";

export interface GenModel {
  id: string;
  provider: string;
  kind: GenKind;
  label: string;
  durations: number[];
  maxSeconds: number;
  aspects: string[];
  default: boolean;
  price: { per: string; usd?: number };
  /** From the model catalog (extend-ai-generation-actions D2): what the model takes. Absent: text only. */
  modes?: { mode: string }[];
  caps?: {
    maxImages?: number;
    resolutions?: string[];
    audioToggle?: boolean;
    draft?: { resolution: string; enhance: string } | null;
  };
  settings?: { key: string; label: string; type: string; default?: unknown; min?: number; max?: number; options?: string[] }[];
  actions?: string[];
  priceAsOf?: string;
}

/** A setting's value as form text. */
function text(v: unknown) {
  return typeof v === "string" || typeof v === "number" ? String(v) : "";
}

/** Whether a model has a mode (`text`, `firstFrame`, `firstLast`, `references`, `sourceVideo`, `sourceAudio`). */
export function supports(m: GenModel | undefined, mode: string) {
  if (!m) return false;
  return (m.modes ?? [{ mode: "text" }]).some((x) => x.mode === mode);
}

/** A model the Generate panel offers: one that makes something from a prompt (not an action-only model). */
function generative(m: GenModel) {
  return ["text", "firstFrame", "firstLast", "references"].some((mode) => supports(m, mode));
}

export interface KeyStatus {
  provider: string;
  label: string;
  keyUrl: string;
  envVar: string;
  /** What the app uses the provider for. */
  usedFor?: string;
  hasKey: boolean;
  source: string | null;
}

export interface GenJob {
  id: string;
  kind: GenKind;
  model: string;
  request: { prompt: string };
  status: "queued" | "running" | "succeeded" | "failed" | "cancelled";
  progress: number | null;
  error: string | null;
  estimateUsd: number | null;
  createdAt: number;
  /** Over a budget: it waits for the person's confirmation. */
  awaiting?: { reasons: string[] } | null;
}

interface Plan {
  estimateUsd: number | null;
  seconds: number;
  trackId: string;
  start: number;
  model?: { priceAsOf?: string };
  budget?: { over: string[] };
}

export interface Catalog {
  models: GenModel[];
  keys: KeyStatus[];
}

const KINDS: { id: GenKind; label: MessageKey; hint: MessageKey }[] = [
  { id: "image", label: "generate.kind.image", hint: "generate.hint.image" },
  { id: "video", label: "generate.kind.video", hint: "generate.hint.video" },
  { id: "voice", label: "generate.kind.voice", hint: "generate.hint.voice" },
  { id: "music", label: "generate.kind.music", hint: "generate.hint.music" },
  { id: "sfx", label: "generate.kind.sfx", hint: "generate.hint.sfx" },
];

/** An example prompt per kind: the prompt's placeholder, and what "Try an example" fills in. */
const PLACEHOLDER: Record<GenKind, MessageKey> = {
  image: "generate.example.image",
  video: "generate.example.video",
  voice: "generate.example.voice",
  music: "generate.example.music",
  sfx: "generate.example.sfx",
};

export function usd(v: number | null | undefined) {
  if (v == null) return tr("generate.costUnknown");
  return v < 0.1 ? `≈ $${v.toFixed(3)}` : `≈ $${v.toFixed(2)}`;
}

export function priceLabel(m: GenModel) {
  const p = m.price;
  if (p.usd == null) return "";
  if (p.per === "image") return tr("generate.price.image", { usd: String(p.usd) });
  if (p.per === "second") return tr("generate.price.second", { usd: String(p.usd) });
  if (p.per === "kiloChar") return tr("generate.price.kiloChar", { usd: String(p.usd) });
  return "";
}

export async function loadCatalog(): Promise<Catalog> {
  try {
    return JSON.parse(await commands.generationCatalog()) as Catalog;
  } catch (e) {
    reportError(e);
    return { models: [], keys: [] };
  }
}

/** Inline key entry for one provider (also used in Settings). */
export function KeyEntry({
  status,
  onSaved,
  onError,
}: {
  status: KeyStatus;
  onSaved: (c: Catalog) => void;
  onError: (e: AppError) => void;
}) {
  const t = useT();
  const [key, setKey] = useState("");
  const [check, setCheck] = useState<KeyCheck | "checking" | null>(null);
  const [removing, setRemoving] = useState(false);
  // Save disables itself (the field empties) and Remove goes with the key: the focus comes back to the field.
  const field = useRef<HTMLInputElement>(null);
  // fal.ai has no free request to try a key with; it is checked on first use.
  const testable = status.provider !== "fal";
  const test = () => {
    setCheck("checking");
    runCommand(commands.testProviderKey(status.provider), setCheck, (e) => {
      setCheck(null);
      onError(e);
    });
  };
  const save = async () => {
    const r = await commands.setProviderKey(status.provider, key);
    if (r.status === "error") return onError(r.error);
    setKey("");
    field.current?.focus();
    onSaved(JSON.parse(r.data) as Catalog);
    if (testable) test();
  };
  const clear = async () => {
    setRemoving(false);
    const r = await commands.clearProviderKey(status.provider);
    if (r.status === "error") return onError(r.error);
    setCheck(null);
    field.current?.focus();
    onSaved(JSON.parse(r.data) as Catalog);
  };
  return (
    <div className="gen-key" data-testid={`key-${status.provider}`}>
      <div className="gen-key-head">
        <strong>{status.label}</strong>
        {status.usedFor && <span className="muted small">{status.usedFor}</span>}
        {status.hasKey ? (
          <span className="badge ok">
            {status.source === "environment"
              ? t("settings.keys.fromEnv", { variable: status.envVar })
              : t("settings.keys.saved")}
          </span>
        ) : (
          <span className="badge">{t("settings.keys.none")}</span>
        )}
      </div>
      <div className="gen-key-row">
        <input
          type="password"
          placeholder={
            status.hasKey ? t("settings.keys.replace") : t("settings.keys.paste")
          }
          ref={field}
          value={key}
          onChange={(e) => setKey(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && key.trim()) fire(save(), onError);
          }}
          aria-label={t("settings.keys.label", { provider: status.label })}
        />
        <button
          className="btn"
          disabled={!key.trim()}
          onClick={() => fire(save(), onError)}
        >
          {t("settings.save")}
        </button>
        {status.hasKey && testable && (
          <button
            className="btn"
            disabled={check === "checking"}
            onClick={test}
            data-testid={`key-test-${status.provider}`}
          >
            {t("settings.keys.test")}
          </button>
        )}
        {status.hasKey && status.source !== "environment" && (
          <button className="btn" onClick={() => setRemoving(true)}>
            {t("settings.remove")}
          </button>
        )}
      </div>
      {removing && status.hasKey && (
        <RemoveKeyConfirm
          provider={status.label}
          onRemove={() => fire(clear(), onError)}
          onCancel={() => setRemoving(false)}
        />
      )}
      {check && (
        <p
          className={
            check === "checking"
              ? "muted small"
              : check.ok
                ? "key-ok small"
                : "key-error small"
          }
          role="status"
          data-testid={`key-check-${status.provider}`}
        >
          {check === "checking" ? t("settings.keys.checking") : check.message}
        </p>
      )}
      <p className="muted small">
        {tRich("settings.keys.where", {
          provider: status.label,
          url: <span className="mono url">{status.keyUrl}</span>,
        })}
      </p>
    </div>
  );
}

function JobRow({ job, onError }: { job: GenJob; onError?: (e: AppError) => void }) {
  const t = useT();
  const waiting = !!job.awaiting && job.status === "queued";
  const running = !waiting && (job.status === "queued" || job.status === "running");
  if (waiting)
    return (
      <li className="gen-job waiting" data-testid="gen-job-waiting">
        <Icon name="media" size={14} />
        <div className="gen-job-text">
          <span className="gen-job-prompt" title={job.request.prompt}>
            {job.request.prompt || job.model}
          </span>
          <span className="muted small">
            {t("generate.job.waiting", {
              hasCost: job.estimateUsd != null ? "yes" : "no",
              cost: usd(job.estimateUsd),
              reasons: job.awaiting?.reasons.join("; ") ?? "",
            })}
          </span>
        </div>
        <button className="btn" onClick={() => runCommand(commands.answerWaitingGeneration(job.id, false), undefined, onError)} data-testid="gen-decline">
          {t("generate.job.decline")}
        </button>
        <button className="btn primary" onClick={() => runCommand(commands.answerWaitingGeneration(job.id, true), undefined, onError)} data-testid="gen-approve">
          {t("generate.job.spendAnyway")}
        </button>
      </li>
    );
  return (
    <li className={`gen-job ${job.status}`} data-testid="gen-job">
      <Icon
        name={job.kind === "image" || job.kind === "video" ? "media" : "audio"}
        size={14}
      />
      <div className="gen-job-text">
        <span className="gen-job-prompt" title={job.request.prompt}>
          {job.request.prompt}
        </span>
        <span className="muted small">
          {t("generate.job.state", { kind: job.kind, status: job.status })}
          {running &&
            job.progress != null &&
            ` ${Math.round(job.progress * 100)}%`}
          {job.estimateUsd != null && ` · ${usd(job.estimateUsd)}`}
          {job.error && ` · ${job.error}`}
        </span>
      </div>
      {running && (
        <button
          className="icon-btn"
          title={t("generate.cancel")}
          aria-label={t("generate.cancelJob", { prompt: job.request.prompt || job.model })}
          onClick={() => runCommand(commands.cancelGeneration(job.id))}
        >
          <Icon name="close" size={13} />
        </button>
      )}
    </li>
  );
}

export function GeneratePanel({ project, playhead, onError }: PanelProps) {
  const t = useT();
  const fail = useCallback((e: AppError) => onError?.(e), [onError]);
  const [catalog, setCatalog] = useState<Catalog>({ models: [], keys: [] });
  const [kind, setKind] = useState<GenKind>("image");
  const [prompt, setPrompt] = useState("");
  const [modelId, setModelId] = useState<string>("");
  const [duration, setDuration] = useState<number | null>(null);
  const [aspect, setAspect] = useState<string>(project.aspectRatio);
  const [voice, setVoice] = useState("");
  const [voices, setVoices] = useState<{ id: string; name: string }[]>([]);
  const [atPlayhead, setAtPlayhead] = useState(true);
  const [jobs, setJobs] = useState<GenJob[]>([]);

  useEffect(() => fire(loadCatalog().then(setCatalog)), []);
  const models = useMemo(
    () => catalog.models.filter((m) => m.kind === kind && generative(m)),
    [catalog, kind],
  );
  // References (extend-ai-generation-actions D3): frames and images of the project, only where the model takes them.
  const [firstFrame, setFirstFrame] = useState("");
  const [lastFrame, setLastFrame] = useState("");
  const [refImages, setRefImages] = useState<string[]>([]);
  const [resolution, setResolution] = useState("");
  const [audioOn, setAudioOn] = useState(true);
  const [draft, setDraft] = useState(false);
  const [settingValues, setSettingValues] = useState<Record<string, unknown>>({});
  const images = project.media.filter((m) => m.kind === "image");
  const model =
    models.find((m) => m.id === modelId) ??
    models.find((m) => m.default) ??
    models[0];
  const key = catalog.keys.find((k) => k.provider === model?.provider);

  const refreshJobs = useCallback(
    () =>
      runCommand(
        commands.generationJobs(),
        (json) => setJobs(JSON.parse(json) as GenJob[]),
        fail,
      ),
    [fail],
  );
  useEffect(() => {
    let live = true;
    runCommand(
      commands.generationJobs(),
      (json) => {
        if (live) setJobs(JSON.parse(json) as GenJob[]);
      },
      fail,
    );
    const un = events.generationUpdated.listen(refreshJobs);
    return () => {
      live = false;
      unlisten(un);
    };
  }, [refreshJobs, fail, project.id]);
  const anyRunning = jobs.some(
    (j) => j.status === "queued" || j.status === "running",
  );
  useEffect(() => {
    if (!anyRunning) return;
    const t = setInterval(refreshJobs, 1500);
    return () => clearInterval(t);
  }, [anyRunning, refreshJobs]);

  const chooseKind = (k: GenKind) => {
    setKind(k);
    setModelId("");
    setDuration(null);
    setFirstFrame("");
    setLastFrame("");
    setRefImages([]);
  };
  const takesFirst = kind === "video" && supports(model, "firstFrame");
  const takesLast = kind === "video" && supports(model, "firstLast");
  const maxRefs = supports(model, "references") ? (model?.caps?.maxImages ?? 0) : 0;
  const refs = useMemo(
    () => [
      ...(takesFirst && firstFrame ? [{ role: "first", media: firstFrame }] : []),
      ...(takesLast && firstFrame && lastFrame ? [{ role: "last", media: lastFrame }] : []),
      ...refImages.slice(0, maxRefs).map((m) => ({ role: "image", media: m })),
    ],
    [takesFirst, takesLast, firstFrame, lastFrame, refImages, maxRefs],
  );
  const tags = refImages.slice(0, maxRefs).map((_, i) => `@Image${i + 1}`);

  const request = useMemo(
    () => ({
      prompt: prompt.trim(),
      model: model?.id ?? null,
      duration: duration ?? (kind === "music" ? 30 : kind === "sfx" ? 5 : null),
      aspect: kind === "image" || kind === "video" ? aspect : null,
      voice: kind === "voice" && voice ? voice : null,
      start: atPlayhead ? Math.round(playhead * 1000) / 1000 : null,
      refs,
      resolution: resolution && model?.caps?.resolutions?.includes(resolution) ? resolution : null,
      audio: model?.caps?.audioToggle ? audioOn : null,
      draft: !!model?.caps?.draft && draft,
      settings: Object.fromEntries(
        Object.entries(settingValues).filter(([k]) => model?.settings?.some((x) => x.key === k)),
      ),
    }),
    [prompt, model, duration, kind, aspect, voice, atPlayhead, playhead, refs, resolution, audioOn, draft, settingValues],
  );

  // Live plan and estimate for the current request (stale answers are ignored by key).
  const reqKey = `${kind}|${JSON.stringify(request)}`;
  const [planned, setPlanned] = useState<{
    key: string;
    plan: Plan | null;
    error: string | null;
  }>({ key: "", plan: null, error: null });
  useEffect(() => {
    if (!request.prompt || !model) return;
    const t = setTimeout(
      () =>
        runCommand(
          commands.planGeneration(kind, JSON.stringify(request)),
          (json) =>
            setPlanned({
              key: reqKey,
              plan: JSON.parse(json) as Plan,
              error: null,
            }),
          (e) => setPlanned({ key: reqKey, plan: null, error: e.message }),
        ),
      250,
    );
    return () => clearTimeout(t);
  }, [kind, request, model, reqKey]);
  const fresh = planned.key === reqKey && !!request.prompt;
  const plan = fresh ? planned.plan : null;
  const planError = fresh ? planned.error : null;
  const [confirmFor, setConfirmFor] = useState<string | null>(null);
  const confirming = confirmFor === reqKey;
  const setConfirming = (on: boolean) => setConfirmFor(on ? reqKey : null);
  // Escape takes the confirmation back, as Cancel does; while it shows, it gets Escape before the editor's keys.
  useEffect(() => {
    if (!confirming) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      setConfirmFor(null);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [confirming]);

  const start = async () => {
    if (!confirming) return setConfirming(true);
    setConfirming(false);
    const r = await commands.startGeneration(kind, JSON.stringify(request));
    if (r.status === "error") return fail(r.error);
    setPrompt("");
    refreshJobs();
  };

  const loadVoices = async () => {
    const r = await commands.listVoices();
    if (r.status === "error") return fail(r.error);
    setVoices(JSON.parse(r.data) as { id: string; name: string }[]);
  };

  return (
    <div className="gen-panel" data-testid="generate-panel">
      <div className="xp-seg gen-kinds" role="tablist">
        {KINDS.map((k) => (
          <button
            key={k.id}
            role="tab"
            aria-selected={kind === k.id}
            className={kind === k.id ? "on" : ""}
            onClick={() => chooseKind(k.id)}
            data-testid={`gen-kind-${k.id}`}
          >
            {t(k.label)}
          </button>
        ))}
      </div>
      {jobs.length === 0 && !prompt && (
        <PanelHint
          panel="generate"
          action={t("generate.tryExample")}
          onAction={() => setPrompt(t(PLACEHOLDER[kind]))}
        >
          {t("generate.panelHint")}
        </PanelHint>
      )}
      <p className="muted small">{t(KINDS.find((k) => k.id === kind)?.hint ?? "generate.hint.image")}</p>
      {key && !key.hasKey && (
        <KeyEntry status={key} onSaved={setCatalog} onError={fail} />
      )}
      <textarea
        className="gen-prompt"
        rows={kind === "voice" ? 5 : 3}
        placeholder={t(PLACEHOLDER[kind])}
        aria-label={t("generate.prompt")}
        value={prompt}
        onChange={(e) => setPrompt(e.target.value)}
        data-testid="gen-prompt"
      />
      {tags.length > 0 && prompt.endsWith("@") && (
        <div className="gen-mentions" role="listbox" data-testid="gen-mentions">
          {tags.map((t) => (
            <button key={t} className="pill" role="option" aria-selected={false} onClick={() => setPrompt(prompt.slice(0, -1) + t + " ")}>
              {t}
            </button>
          ))}
        </div>
      )}
      <div className="gen-grid">
        <label className="gen-wide">
          <span>{t("generate.model")}</span>
          <select
            value={model?.id ?? ""}
            onChange={(e) => setModelId(e.target.value)}
            data-testid="gen-model"
          >
            {models.map((m) => (
              <option key={m.id} value={m.id}>
                {m.label} {priceLabel(m) && `(${priceLabel(m)})`}
              </option>
            ))}
          </select>
        </label>
        {(kind === "image" || kind === "video") &&
          model &&
          model.aspects.length > 0 && (
            <label>
              <span>{t("generate.aspect")}</span>
              <select
                value={aspect}
                onChange={(e) => setAspect(e.target.value)}
              >
                {[...new Set([project.aspectRatio, ...model.aspects])].map(
                  (a) => (
                    <option key={a} value={a}>
                      {a}
                    </option>
                  ),
                )}
              </select>
            </label>
          )}
        {kind === "video" && model && model.durations.length > 0 && (
          <label>
            <span>{t("generate.length")}</span>
            <select
              value={duration ?? model.durations[0]}
              onChange={(e) => setDuration(Number(e.target.value))}
            >
              {model.durations.map((d) => (
                <option key={d} value={d}>
                  {t("generate.seconds", { seconds: d })}
                </option>
              ))}
            </select>
          </label>
        )}
        {(kind === "music" || kind === "sfx") && (
          <label>
            <span>{t("generate.lengthSeconds")}</span>
            <input
              type="number"
              min={kind === "music" ? 3 : 0.5}
              max={kind === "music" ? 300 : 30}
              step={kind === "music" ? 1 : 0.5}
              value={duration ?? (kind === "music" ? 30 : 5)}
              onChange={(e) => setDuration(Number(e.target.value))}
            />
          </label>
        )}
        {kind === "voice" && (
          <label>
            <span>{t("generate.voice")}</span>
            {voices.length > 0 ? (
              <select value={voice} onChange={(e) => setVoice(e.target.value)}>
                <option value="">{t("generate.voiceDefault")}</option>
                {voices.map((v) => (
                  <option key={v.id} value={v.id}>
                    {v.name}
                  </option>
                ))}
              </select>
            ) : (
              <div className="gen-key-row">
                <input
                  placeholder={t("generate.voiceDefault")}
                  aria-label={t("generate.voice")}
                  value={voice}
                  onChange={(e) => setVoice(e.target.value)}
                />
                <button
                  className="btn"
                  disabled={!key?.hasKey}
                  onClick={() => fire(loadVoices(), fail)}
                >
                  {t("generate.listVoices")}
                </button>
              </div>
            )}
          </label>
        )}
      </div>
      {(takesFirst || takesLast || maxRefs > 0 || model?.caps?.resolutions?.length || model?.caps?.audioToggle || model?.caps?.draft || model?.settings?.length) && (
        <div className="gen-grid" data-testid="gen-inputs">
          {takesFirst && (
            <label>
              <span>{t("generate.firstFrame")}</span>
              <select value={firstFrame} onChange={(e) => setFirstFrame(e.target.value)} data-testid="gen-first-frame">
                <option value="">{t("generate.noFrame")}</option>
                {images.map((m) => (
                  <option key={m.id} value={m.id}>
                    {m.name}
                  </option>
                ))}
              </select>
            </label>
          )}
          {takesLast && (
            <label>
              <span>{t("generate.lastFrame")}</span>
              <select value={lastFrame} onChange={(e) => setLastFrame(e.target.value)} data-testid="gen-last-frame">
                <option value="">{t("generate.noFrame")}</option>
                {images.map((m) => (
                  <option key={m.id} value={m.id}>
                    {m.name}
                  </option>
                ))}
              </select>
            </label>
          )}
          {maxRefs > 0 && (
            <label>
              <span>
                {t("generate.references", { count: refImages.length, max: maxRefs })}{" "}
                {tags.length > 0 && <span className="muted small">{tags.join(" ")}</span>}
              </span>
              <select
                value=""
                disabled={refImages.length >= maxRefs}
                onChange={(e) => e.target.value && setRefImages((r) => [...r, e.target.value])}
                data-testid="gen-add-ref"
              >
                <option value="">{t("generate.addImage")}</option>
                {images.map((m) => (
                  <option key={m.id} value={m.id}>
                    {m.name}
                  </option>
                ))}
              </select>
            </label>
          )}
          {!!model?.caps?.resolutions?.length && (
            <label>
              <span>{t("generate.resolution")}</span>
              <select value={resolution || model.caps.resolutions[model.caps.resolutions.length - 1]} onChange={(e) => setResolution(e.target.value)} data-testid="gen-resolution">
                {model.caps.resolutions.map((r) => (
                  <option key={r}>{r}</option>
                ))}
              </select>
            </label>
          )}
          {model?.caps?.audioToggle && (
            <label className="gen-check">
              <input type="checkbox" checked={audioOn} onChange={(e) => setAudioOn(e.target.checked)} data-testid="gen-audio" />{" "}
              {t("generate.withSound")}
            </label>
          )}
          {model?.caps?.draft && (
            <label className="gen-check">
              <input type="checkbox" checked={draft} onChange={(e) => setDraft(e.target.checked)} data-testid="gen-draft" />{" "}
              {t("generate.draft", { resolution: model.caps.draft.resolution })}
            </label>
          )}
          {model?.settings?.map((st) => (
            <label key={st.key}>
              <span>{st.label}</span>
              {st.type === "select" ? (
                <select value={text(settingValues[st.key] ?? st.default)} onChange={(e) => setSettingValues((v) => ({ ...v, [st.key]: e.target.value }))}>
                  {(st.options ?? []).map((o) => (
                    <option key={o}>{o}</option>
                  ))}
                </select>
              ) : st.type === "boolean" ? (
                <input type="checkbox" checked={Boolean(settingValues[st.key] ?? st.default)} onChange={(e) => setSettingValues((v) => ({ ...v, [st.key]: e.target.checked }))} />
              ) : (
                <input
                  type={st.type === "text" ? "text" : "number"}
                  min={st.min}
                  max={st.max}
                  step={st.type === "integer" ? 1 : 0.1}
                  value={text(settingValues[st.key] ?? st.default)}
                  onChange={(e) => setSettingValues((v) => ({ ...v, [st.key]: st.type === "text" ? e.target.value : Number(e.target.value) }))}
                />
              )}
            </label>
          ))}
        </div>
      )}
      {refs.length > 0 && (
        <p className="muted small" data-testid="gen-upload-note">
          {t("generate.uploadNote", { known: key ? "yes" : "no", provider: key?.label ?? "" })}
        </p>
      )}
      {kind === "voice" && key?.hasKey && (
        <CloneVoice
          project={project}
          onCloned={(v) => {
            setVoices((vs) => [...vs.filter((x) => x.id !== v.id), v]);
            setVoice(v.id);
          }}
          onError={fail}
        />
      )}
      <label className="gen-check">
        <input
          type="checkbox"
          checked={atPlayhead}
          onChange={(e) => setAtPlayhead(e.target.checked)}
        />{" "}
        {t("generate.atPlayhead", { time: playhead.toFixed(2) })}
      </label>
      {planError && <p className="xp-error small">{planError}</p>}
      {plan && (
        <p className="gen-estimate" data-testid="gen-estimate">
          {t("generate.estimate", {
            cost: usd(plan.estimateUsd),
            seconds: plan.seconds.toFixed(1),
            track: project.tracks.find((k) => k.id === plan.trackId)?.name ?? plan.trackId,
            known: key ? "yes" : "no",
            provider: key?.label ?? "",
            hasAsOf: plan.model?.priceAsOf ? "yes" : "no",
            asOf: plan.model?.priceAsOf ?? "",
          })}
        </p>
      )}
      {plan?.budget && plan.budget.over.length > 0 && (
        <p className="key-error small" data-testid="gen-over-budget">
          {t("generate.overBudget", { reasons: plan.budget.over.join("; ") })}
        </p>
      )}
      <div className="xp-actions">
        {confirming && (
          <button className="btn" onClick={() => setConfirming(false)}>
            {t("generate.cancel")}
          </button>
        )}
        <button
          className={`btn primary${confirming ? " warn" : ""}`}
          disabled={!plan || !key?.hasKey}
          onClick={(e) => {
            // The second click of a double-click on Generate lands on Confirm: it does not confirm the spend.
            if (confirming && e.detail > 1) return;
            fire(start(), fail);
          }}
          // Holding Enter repeats the key, and each repeat would click: the repeat would confirm the spend.
          onKeyDown={(e) => {
            if (e.repeat) e.preventDefault();
          }}
          data-testid="gen-start"
        >
          {confirming ? t("generate.confirm", { cost: usd(plan?.estimateUsd) }) : t("generate.start")}
        </button>
      </div>
      {jobs.length > 0 && (
        <>
          <h4 className="gen-jobs-title">{t("generate.jobs")}</h4>
          <ul className="gen-jobs">
            {jobs.slice(0, 12).map((j) => (
              <JobRow key={j.id} job={j} onError={fail} />
            ))}
          </ul>
        </>
      )}
    </div>
  );
}

/** Makes an ElevenLabs voice from a stretch of a media item's sound (10–90 s), after the person confirms consent. */
function CloneVoice({
  project,
  onCloned,
  onError,
}: {
  project: PanelProps["project"];
  onCloned: (v: { id: string; name: string }) => void;
  onError: (e: AppError) => void;
}) {
  const t = useT();
  const sources = project.media.filter((m) => (m.kind === "audio" || m.kind === "video") && (m.durationSeconds ?? 0) > 0);
  const [open, setOpen] = useState(false);
  const [name, setName] = useState("");
  const [mediaId, setMediaId] = useState("");
  const [from, setFrom] = useState(0);
  const [consent, setConsent] = useState(false);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<string | null>(null);
  const media = sources.find((m) => m.id === (mediaId || sources[0]?.id));
  const length = Math.min(90, Math.max(0, (media?.durationSeconds ?? 0) - from));
  if (!open)
    return (
      <button className="btn" onClick={() => setOpen(true)} data-testid="clone-open">
        {t("generate.clone.open")}
      </button>
    );
  const clone = async () => {
    if (!media) return;
    setBusy(true);
    setDone(null);
    const r = await commands.cloneVoice(name, media.id, from, from + length, consent);
    setBusy(false);
    if (r.status === "error") return onError(r.error);
    const v = JSON.parse(r.data) as { id: string; name: string; labels?: { requiresVerification?: boolean } };
    // Each clone is its own confirmation.
    setConsent(false);
    if (v.labels?.requiresVerification) {
      setDone(t("generate.clone.verify", { name: v.name }));
      return;
    }
    setDone(t("generate.clone.ready", { name: v.name }));
    onCloned(v);
  };
  return (
    <div className="gen-clone" data-testid="clone-voice">
      <strong>{t("generate.clone.title")}</strong>
      <p className="muted small">{t("generate.clone.about")}</p>
      {sources.length === 0 ? (
        <p className="muted small">{t("generate.clone.noSources")}</p>
      ) : (
        <>
          <label>
            <span>{t("generate.clone.name")}</span>
            <input value={name} onChange={(e) => setName(e.target.value)} placeholder={t("generate.clone.namePlaceholder")} data-testid="clone-name" />
          </label>
          <label>
            <span>{t("generate.clone.from")}</span>
            <select
              value={media?.id ?? ""}
              onChange={(e) => {
                setMediaId(e.target.value);
                // Another clip may be another speaker: the confirmation is asked again.
                setConsent(false);
              }}
              data-testid="clone-media"
            >
              {sources.map((m) => (
                <option key={m.id} value={m.id}>
                  {m.name}
                </option>
              ))}
            </select>
          </label>
          <label>
            <span>{t("generate.clone.startAt")}</span>
            <input
              type="number"
              min={0}
              step={1}
              value={from}
              onChange={(e) => setFrom(Math.max(0, Number(e.target.value) || 0))}
              data-testid="clone-from"
            />
          </label>
          <p className="muted small" data-testid="clone-length">
            {length >= 10 ? t("generate.clone.uses", { seconds: Math.round(length) }) : t("generate.clone.tooShort")}
          </p>
          <label className="gen-check">
            <input type="checkbox" checked={consent} onChange={(e) => setConsent(e.target.checked)} data-testid="clone-consent" />
            <span>{t("generate.clone.consent")}</span>
          </label>
          <button
            className="btn primary"
            disabled={busy || !consent || !name.trim() || length < 10}
            onClick={() => fire(clone(), onError)}
            data-testid="clone-start"
          >
            {busy ? t("generate.clone.cloning") : t("generate.clone.start")}
          </button>
        </>
      )}
      {done && (
        <p className="key-ok small" role="status" data-testid="clone-done">
          {done}
        </p>
      )}
    </div>
  );
}
