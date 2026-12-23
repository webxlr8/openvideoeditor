// The AI action card (extend-ai-generation-actions D5, D6): opened from the timeline's AI menu or the Inspector's AI
// section, it shows the action's options, the estimate in USD with the price date, whether it is over a budget, and
// that the clip is uploaded to the provider. Nothing is spent until the person confirms the price. Mounted once.

import { useEffect, useMemo, useState } from "react";
import { commands } from "../bridge";
import type { AppError } from "../bindings";
import { KeyEntry, type KeyStatus, loadCatalog, usd } from "../Generate";
import { useT } from "../i18n";
import { fire, reportError } from "../notify";
import { useModalKeys } from "../useModalKeys";
import { type AiActionAsk, actionRequest, onAiAction } from "./aiActions";

interface ActionPlan {
  estimateUsd: number | null;
  seconds: number;
  model: { id: string; label: string; provider: string; priceAsOf?: string };
  budget?: {
    over: string[];
    projectSpentUsd: number;
    projectBudgetUsd: number | null;
  };
}

/** Actions whose result can replace the clip's media. */
const VISUAL = ["upscale", "reframe", "lipsync", "edit", "rerun", "enhance"];
/** Actions that send the clip. */
const SOURCED = [
  "upscale",
  "reframe",
  "lipsync",
  "edit",
  "v2sfx",
  "v2music",
  "dub",
  "cleanup",
  "voicechange",
];

export function AiActionHost({ onError }: { onError?: (e: AppError) => void }) {
  const [ask, setAsk] = useState<AiActionAsk | null>(null);
  useEffect(() => onAiAction(setAsk), []);
  if (!ask) return null;
  return (
    <AiActionCard
      key={`${ask.itemId}:${ask.action.kind}`}
      ask={ask}
      onClose={() => setAsk(null)}
      onError={onError}
    />
  );
}

function AiActionCard({
  ask,
  onClose,
  onError,
}: {
  ask: AiActionAsk;
  onClose: () => void;
  onError?: (e: AppError) => void;
}) {
  const t = useT();
  const box = useModalKeys<HTMLDivElement>(onClose);
  const kind = ask.action.kind;
  const fail = (e: AppError) => (onError ? onError(e) : reportError(e));
  const [model, setModel] = useState(ask.action.models[0] ?? "");
  const [replace, setReplace] = useState(false);
  const [wholeMedia, setWholeMedia] = useState(false);
  const [prompt, setPrompt] = useState("");
  const [language, setLanguage] = useState("es");
  const [voice, setVoice] = useState("");
  const [aspect, setAspect] = useState("9:16");
  const [audioMedia, setAudioMedia] = useState(ask.audio[0]?.id ?? "");
  const [name, setName] = useState("");
  const [consent, setConsent] = useState(false);
  const [plan, setPlan] = useState<ActionPlan | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [confirmFor, setConfirmFor] = useState<string | null>(null);
  const [done, setDone] = useState<string | null>(null);
  // The provider's key: without one the card asks for it here, rather than after the spend is confirmed.
  const [keys, setKeys] = useState<KeyStatus[] | null>(null);
  useEffect(() => fire(loadCatalog().then((c) => setKeys(c.keys))), []);

  const request = useMemo(
    () =>
      actionRequest(ask.itemId, kind, {
        model,
        replace,
        wholeMedia,
        prompt,
        language: kind === "dub" ? language : undefined,
        voice: kind === "voicechange" ? voice : undefined,
        aspect: kind === "reframe" ? aspect : undefined,
        audioMedia: kind === "lipsync" ? audioMedia : undefined,
      }),
    [
      ask.itemId,
      kind,
      model,
      replace,
      wholeMedia,
      prompt,
      language,
      voice,
      aspect,
      audioMedia,
    ],
  );
  const json = JSON.stringify(request);
  // A change of the request asks for the confirmation again.
  const confirming = confirmFor === json;
  useEffect(() => {
    if (kind === "voiceclone") return;
    let live = true;
    commands
      .planGeneration("video", json)
      .then((r) => {
        if (!live) return;
        if (r.status === "error") {
          setPlan(null);
          setProblem(r.error.message);
        } else {
          setPlan(JSON.parse(r.data) as ActionPlan);
          setProblem(null);
        }
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [json, kind]);

  const over = plan?.budget?.over ?? [];
  const key = keys?.find((k) => k.provider === plan?.model.provider);
  const needsKey = !!key && !key.hasKey;
  const start = async () => {
    if (!confirming) return setConfirmFor(json);
    const r = await commands.startGeneration("video", json);
    if (r.status === "error") return fail(r.error);
    onClose();
  };
  const clone = async () => {
    const r = await commands.cloneVoiceFromClip(
      ask.itemId,
      name.trim(),
      consent,
    );
    setConsent(false);
    if (r.status === "error") return fail(r.error);
    const v = JSON.parse(r.data) as { name: string };
    setDone(v.name);
  };

  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label={ask.action.label}
      data-testid="ai-action-card"
    >
      <div className="modal xp-modal" ref={box}>
        <h3>
          {ask.action.label} · <span className="muted">{ask.itemName}</span>
        </h3>
        {kind === "voiceclone" ? (
          <>
            <p className="muted small">{t("aiAction.clone.about")}</p>
            <label>
              <span>{t("aiAction.clone.name")}</span>
              <input
                value={name}
                onChange={(e) => setName(e.target.value)}
                data-testid="ai-clone-name"
              />
            </label>
            <label className="gen-check">
              <input
                type="checkbox"
                checked={consent}
                onChange={(e) => setConsent(e.target.checked)}
                data-testid="ai-clone-consent"
              />
              <span>{t("aiAction.clone.consent")}</span>
            </label>
            {done && (
              <p
                className="key-ok small"
                role="status"
                data-testid="ai-clone-done"
              >
                {t("aiAction.clone.done", { name: done })}
              </p>
            )}
            <div className="xp-actions">
              <button className="btn" onClick={onClose}>
                {t("aiAction.close")}
              </button>
              <button
                className="btn primary"
                disabled={!consent || !name.trim()}
                onClick={() => fire(clone(), fail)}
                data-testid="ai-clone-start"
              >
                {t("aiAction.clone.start")}
              </button>
            </div>
          </>
        ) : (
          <>
            {ask.action.models.length > 1 && (
              <label>
                <span>{t("aiAction.model")}</span>
                <select
                  value={model}
                  onChange={(e) => setModel(e.target.value)}
                  data-testid="ai-model"
                >
                  {ask.action.models.map((m) => (
                    <option key={m} value={m}>
                      {m}
                    </option>
                  ))}
                </select>
              </label>
            )}
            {(kind === "edit" ||
              kind === "v2sfx" ||
              kind === "v2music" ||
              kind === "reframe") && (
              <label>
                <span>
                  {kind === "edit" ? t("aiAction.whatToChange") : t("aiAction.prompt")}
                </span>
                <input
                  value={prompt}
                  onChange={(e) => setPrompt(e.target.value)}
                  data-testid="ai-prompt"
                />
              </label>
            )}
            {kind === "reframe" && (
              <label>
                <span>{t("aiAction.aspect")}</span>
                <select
                  value={aspect}
                  onChange={(e) => setAspect(e.target.value)}
                  data-testid="ai-aspect"
                >
                  {["9:16", "1:1", "16:9"].map((a) => (
                    <option key={a}>{a}</option>
                  ))}
                </select>
              </label>
            )}
            {kind === "dub" && (
              <label>
                <span>{t("aiAction.language")}</span>
                <input
                  value={language}
                  onChange={(e) => setLanguage(e.target.value)}
                  data-testid="ai-language"
                />
              </label>
            )}
            {kind === "voicechange" && (
              <label>
                <span>{t("aiAction.voice")}</span>
                <input
                  value={voice}
                  onChange={(e) => setVoice(e.target.value)}
                  placeholder={t("aiAction.voicePlaceholder")}
                  data-testid="ai-voice"
                />
              </label>
            )}
            {kind === "lipsync" && (
              <label>
                <span>{t("aiAction.speech")}</span>
                <select
                  value={audioMedia}
                  onChange={(e) => setAudioMedia(e.target.value)}
                  data-testid="ai-audio"
                >
                  {ask.audio.map((m) => (
                    <option key={m.id} value={m.id}>
                      {m.name}
                    </option>
                  ))}
                </select>
              </label>
            )}
            {VISUAL.includes(kind) && (
              <label className="gen-check">
                <input
                  type="checkbox"
                  checked={replace}
                  onChange={(e) => setReplace(e.target.checked)}
                  data-testid="ai-replace"
                />
                <span>{t("aiAction.replace")}</span>
              </label>
            )}
            {SOURCED.includes(kind) && (
              <label className="gen-check">
                <input
                  type="checkbox"
                  checked={!wholeMedia}
                  onChange={(e) => setWholeMedia(!e.target.checked)}
                  data-testid="ai-range-only"
                />
                <span>{t("aiAction.rangeOnly")}</span>
              </label>
            )}
            {SOURCED.includes(kind) && plan && (
              <p className="muted small" data-testid="ai-upload-note">
                {t("aiAction.upload", {
                  provider: plan.model.provider === "fal" ? "fal.ai" : plan.model.provider,
                })}
              </p>
            )}
            {key && needsKey && <KeyEntry status={key} onSaved={(c) => setKeys(c.keys)} onError={fail} />}
            {problem && <p className="xp-error small">{problem}</p>}
            {plan && (
              <p className="gen-estimate" data-testid="ai-estimate">
                {t("aiAction.estimate", {
                  cost: usd(plan.estimateUsd),
                  model: plan.model.label,
                  hasAsOf: plan.model.priceAsOf ? "yes" : "no",
                  asOf: plan.model.priceAsOf ?? "",
                })}
              </p>
            )}
            {over.length > 0 && (
              <p className="key-error small" data-testid="ai-over-budget">
                {t("aiAction.overBudget", { reasons: over.join("; ") })}
              </p>
            )}
            <div className="xp-actions">
              <button className="btn" onClick={onClose}>
                {t("aiAction.cancel")}
              </button>
              <button
                className={`btn primary${confirming ? " warn" : ""}`}
                disabled={!plan || needsKey}
                onClick={(e) => {
                  // The second click of a double-click on Start lands on Confirm: it does not confirm the spend.
                  if (confirming && e.detail > 1) return;
                  fire(start(), fail);
                }}
                // Holding Enter repeats the key, and each repeat would click: the repeat would confirm the spend.
                onKeyDown={(e) => {
                  if (e.repeat) e.preventDefault();
                }}
                data-testid="ai-start"
              >
                {confirming
                  ? over.length > 0
                    ? t("aiAction.spendAnyway", { cost: usd(plan?.estimateUsd) })
                    : t("aiAction.confirm", { cost: usd(plan?.estimateUsd) })
                  : t("aiAction.start")}
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
