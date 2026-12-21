// Generate panel (change 14): images, video, voice, music and sound effects with the person's own provider keys.
// The estimate is shown before anything is spent; generating needs a second, explicit confirmation. A pending
// placeholder appears on the timeline at once and is filled when the job finishes.

import { useCallback, useEffect, useMemo, useState } from "react";
import { commands, events } from "./bridge";
import type { AppError, KeyCheck } from "./bindings";
import { useT } from "./i18n";
import { tRich } from "./i18n/rich";
import { Icon } from "./icons";
import { fire, reportError, runCommand, unlisten } from "./notify";
import { PanelHint } from "./onboarding/PanelHint";
import type { PanelProps } from "./Panels";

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

const KINDS: { id: GenKind; label: string; hint: string }[] = [
  {
    id: "image",
    label: "Image",
    hint: "A still, placed as a clip on the Overlay track.",
  },
  {
    id: "video",
    label: "Video",
    hint: "A short shot from a description, or from a first frame.",
  },
  {
    id: "voice",
    label: "Voice",
    hint: "Narration from text, on the Audio track.",
  },
  { id: "music", label: "Music", hint: "A music bed from a description." },
  { id: "sfx", label: "Sound", hint: "A sound effect." },
];

const PLACEHOLDER: Record<GenKind, string> = {
  image: "A lighthouse on a cliff at dawn, soft mist, wide shot",
  video: "Slow push-in on waves breaking against a harbour wall at sunrise",
  voice: "Every morning, the harbour wakes before the town does.",
  music: "Calm ambient piano with soft strings, 70 bpm, hopeful",
  sfx: "Seagulls and distant waves",
};

export function usd(v: number | null | undefined) {
  if (v == null) return "cost unknown";
  return v < 0.1 ? `≈ $${v.toFixed(3)}` : `≈ $${v.toFixed(2)}`;
}

export function priceLabel(m: GenModel) {
  const p = m.price;
  if (p.usd == null) return "";
  if (p.per === "image") return `$${p.usd}/image`;
  if (p.per === "second") return `$${p.usd}/s`;
  if (p.per === "kiloChar") return `$${p.usd}/1k chars`;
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
    onSaved(JSON.parse(r.data) as Catalog);
    if (testable) test();
  };
  const clear = async () => {
    const r = await commands.clearProviderKey(status.provider);
    if (r.status === "error") return onError(r.error);
    setCheck(null);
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
          value={key}
          onChange={(e) => setKey(e.target.value)}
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
          <button className="btn" onClick={() => fire(clear(), onError)}>
            {t("settings.remove")}
          </button>
        )}
      </div>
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
            Over budget, waits for you{job.estimateUsd != null && ` · ${usd(job.estimateUsd)}`}: {job.awaiting?.reasons.join("; ")}
          </span>
        </div>
        <button className="btn" onClick={() => runCommand(commands.answerWaitingGeneration(job.id, false), undefined, onError)} data-testid="gen-decline">
          Decline
        </button>
        <button className="btn primary" onClick={() => runCommand(commands.answerWaitingGeneration(job.id, true), undefined, onError)} data-testid="gen-approve">
          Spend anyway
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
          {job.kind} · {job.status === "succeeded" ? "done" : job.status}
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
          title="Cancel"
          aria-label="Cancel"
          onClick={() => runCommand(commands.cancelGeneration(job.id))}
        >
          <Icon name="close" size={13} />
        </button>
      )}
    </li>
  );
}

export function GeneratePanel({ project, playhead, onError }: PanelProps) {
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
            {k.label}
          </button>
        ))}
      </div>
      {jobs.length === 0 && !prompt && (
        <PanelHint
          panel="generate"
          action="Try an example"
          onAction={() => setPrompt(PLACEHOLDER[kind])}
        >
          Generate makes pictures, video, voice and music from a description, with your own provider keys.
        </PanelHint>
      )}
      <p className="muted small">{KINDS.find((k) => k.id === kind)?.hint}</p>
      {key && !key.hasKey && (
        <KeyEntry status={key} onSaved={setCatalog} onError={fail} />
      )}
      <textarea
        className="gen-prompt"
        rows={kind === "voice" ? 5 : 3}
        placeholder={PLACEHOLDER[kind]}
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
          <span>Model</span>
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
              <span>Aspect</span>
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
            <span>Length</span>
            <select
              value={duration ?? model.durations[0]}
              onChange={(e) => setDuration(Number(e.target.value))}
            >
              {model.durations.map((d) => (
                <option key={d} value={d}>
                  {d} s
                </option>
              ))}
            </select>
          </label>
        )}
        {(kind === "music" || kind === "sfx") && (
          <label>
            <span>Length (s)</span>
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
            <span>Voice</span>
            {voices.length > 0 ? (
              <select value={voice} onChange={(e) => setVoice(e.target.value)}>
                <option value="">Default</option>
                {voices.map((v) => (
                  <option key={v.id} value={v.id}>
                    {v.name}
                  </option>
                ))}
              </select>
            ) : (
              <div className="gen-key-row">
                <input
                  placeholder="Default"
                  value={voice}
                  onChange={(e) => setVoice(e.target.value)}
                />
                <button
                  className="btn"
                  disabled={!key?.hasKey}
                  onClick={() => fire(loadVoices(), fail)}
                >
                  List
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
              <span>First frame</span>
              <select value={firstFrame} onChange={(e) => setFirstFrame(e.target.value)} data-testid="gen-first-frame">
                <option value="">None</option>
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
              <span>Last frame</span>
              <select value={lastFrame} onChange={(e) => setLastFrame(e.target.value)} data-testid="gen-last-frame">
                <option value="">None</option>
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
                References ({refImages.length}/{maxRefs}) {tags.length > 0 && <span className="muted small">{tags.join(" ")}</span>}
              </span>
              <select
                value=""
                disabled={refImages.length >= maxRefs}
                onChange={(e) => e.target.value && setRefImages((r) => [...r, e.target.value])}
                data-testid="gen-add-ref"
              >
                <option value="">Add an image…</option>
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
              <span>Resolution</span>
              <select value={resolution || model.caps.resolutions[model.caps.resolutions.length - 1]} onChange={(e) => setResolution(e.target.value)} data-testid="gen-resolution">
                {model.caps.resolutions.map((r) => (
                  <option key={r}>{r}</option>
                ))}
              </select>
            </label>
          )}
          {model?.caps?.audioToggle && (
            <label className="gen-check">
              <input type="checkbox" checked={audioOn} onChange={(e) => setAudioOn(e.target.checked)} data-testid="gen-audio" /> With sound
            </label>
          )}
          {model?.caps?.draft && (
            <label className="gen-check">
              <input type="checkbox" checked={draft} onChange={(e) => setDraft(e.target.checked)} data-testid="gen-draft" /> Draft at{" "}
              {model.caps.draft.resolution} (enhance it later)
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
          References are uploaded to {key?.label ?? "the provider"} with your key.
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
        Place at the playhead ({playhead.toFixed(2)} s); otherwise after the
        last clip
      </label>
      {planError && <p className="xp-error small">{planError}</p>}
      {plan && (
        <p className="gen-estimate" data-testid="gen-estimate">
          {usd(plan.estimateUsd)} · {plan.seconds.toFixed(1)} s on{" "}
          {project.tracks.find((t) => t.id === plan.trackId)?.name ??
            plan.trackId}{" "}
          · billed to your {key?.label ?? "provider"} account
          {plan.model?.priceAsOf && ` · prices as of ${plan.model.priceAsOf}`}
        </p>
      )}
      {plan?.budget && plan.budget.over.length > 0 && (
        <p className="key-error small" data-testid="gen-over-budget">
          Over budget: {plan.budget.over.join("; ")}.
        </p>
      )}
      <div className="xp-actions">
        {confirming && (
          <button className="btn" onClick={() => setConfirming(false)}>
            Cancel
          </button>
        )}
        <button
          className={`btn primary${confirming ? " warn" : ""}`}
          disabled={!plan || !key?.hasKey}
          onClick={() => fire(start(), fail)}
          data-testid="gen-start"
        >
          {confirming ? `Confirm: spend ${usd(plan?.estimateUsd)}` : "Generate"}
        </button>
      </div>
      {jobs.length > 0 && (
        <>
          <h4 className="gen-jobs-title">Jobs</h4>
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
        Clone a voice…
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
      setDone(`ElevenLabs made “${v.name}” but holds it until you verify it is your voice in your ElevenLabs account.`);
      return;
    }
    setDone(`“${v.name}” is ready and picked for this voice-over.`);
    onCloned(v);
  };
  return (
    <div className="gen-clone" data-testid="clone-voice">
      <strong>Clone a voice</strong>
      <p className="muted small">
        ElevenLabs learns a voice from 10 to 90 seconds of clear speech in your project. The sample is sent to
        ElevenLabs only, and the voice is added to your ElevenLabs account.
      </p>
      {sources.length === 0 ? (
        <p className="muted small">Add a clip with someone speaking to the project first.</p>
      ) : (
        <>
          <label>
            <span>Name</span>
            <input value={name} onChange={(e) => setName(e.target.value)} placeholder="e.g. Ana" data-testid="clone-name" />
          </label>
          <label>
            <span>From</span>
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
            <span>Start at (s)</span>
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
            {length >= 10 ? `Uses ${Math.round(length)} s of sound.` : "Less than 10 s of sound from here: start earlier or pick a longer clip."}
          </p>
          <label className="gen-check">
            <input type="checkbox" checked={consent} onChange={(e) => setConsent(e.target.checked)} data-testid="clone-consent" />
            <span>I am this speaker, or I have their permission to clone their voice.</span>
          </label>
          <button
            className="btn primary"
            disabled={busy || !consent || !name.trim() || length < 10}
            onClick={() => fire(clone(), onError)}
            data-testid="clone-start"
          >
            {busy ? "Cloning…" : "Clone voice"}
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
