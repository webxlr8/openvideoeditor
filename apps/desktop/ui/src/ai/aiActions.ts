// AI actions on clips (extend-ai-generation-actions D6, D8): what the app offers for a clip, why an action is not
// available, and the request a chosen action becomes. The timeline's context menu and the Inspector's AI section
// list the actions; the AI action card (AiActionHost) prices and starts one.

import { commands } from "../bridge";
import { t } from "../i18n";
import type { MenuItem } from "../Menu";

export interface ClipAction {
  kind: string;
  label: string;
  available: boolean;
  reason?: string;
  models: string[];
}

/** A clip action the person picked: the card for it opens. */
export interface AiActionAsk {
  itemId: string;
  itemName: string;
  action: ClipAction;
  /** Sound media of the project (lip sync's new speech). */
  audio: { id: string; name: string }[];
}

const EVENT = "ove-ai-action";

/** Opens the AI action card for a clip action. */
export function askAiAction(ask: AiActionAsk) {
  window.dispatchEvent(new CustomEvent<AiActionAsk>(EVENT, { detail: ask }));
}

export function onAiAction(f: (ask: AiActionAsk) => void): () => void {
  const h = (e: Event) => f((e as CustomEvent<AiActionAsk>).detail);
  window.addEventListener(EVENT, h);
  return () => window.removeEventListener(EVENT, h);
}

/** The actions for a clip, each available or with its reason. */
export async function loadClipActions(itemId: string): Promise<ClipAction[]> {
  const r = await commands.clipActions(itemId);
  if (r.status === "error") throw new Error(r.error.message);
  return JSON.parse(r.data) as ClipAction[];
}

/** Context-menu entries for a clip's AI actions; an unavailable one is disabled and says why. */
export function aiMenuItems(
  actions: ClipAction[],
  pick: (a: ClipAction) => void,
): MenuItem[] {
  return actions.map((a) => ({
    id: `ai-${a.kind}`,
    label: a.available
      ? a.label
      : `${a.label} — ${a.reason ?? t("aiAction.unavailable")}`,
    title: a.reason,
    onSelect: a.available ? () => pick(a) : undefined,
  }));
}

/** The request a clip action becomes (`startGeneration` / `planGeneration`). */
export function actionRequest(
  itemId: string,
  kind: string,
  o: {
    model?: string | null;
    replace?: boolean;
    wholeMedia?: boolean;
    prompt?: string;
    language?: string;
    voice?: string;
    aspect?: string;
    audioMedia?: string;
  },
) {
  return {
    prompt: o.prompt ?? "",
    model: o.model || null,
    aspect: o.aspect || null,
    language: o.language || null,
    voice: o.voice || null,
    refs: o.audioMedia ? [{ role: "audio", media: o.audioMedia }] : [],
    action: { kind, itemId, replace: !!o.replace, rangeOnly: !o.wholeMedia },
  };
}

const TAKES_KEY = "ove.ai.showTakes";
const TAKES_EVENT = "ove-ai-takes";

/** Whether the lanes that hold AI takes are shown in the timeline (a per-window convenience). */
export function takesShown(): boolean {
  try {
    return localStorage.getItem(TAKES_KEY) !== "0";
  } catch {
    return true;
  }
}

export function setTakesShown(on: boolean) {
  try {
    localStorage.setItem(TAKES_KEY, on ? "1" : "0");
  } catch {
    // Storage can be unavailable; the choice then lasts until the window reloads.
  }
  window.dispatchEvent(new CustomEvent(TAKES_EVENT, { detail: on }));
}

export function onTakesShown(f: (on: boolean) => void): () => void {
  const h = (e: Event) => f((e as CustomEvent<boolean>).detail);
  window.addEventListener(TAKES_EVENT, h);
  return () => window.removeEventListener(TAKES_EVENT, h);
}

/** A lane the app made for AI takes. */
export function isTakeLane(t: { id: string; name?: string }) {
  return t.id.startsWith("t_takes");
}
