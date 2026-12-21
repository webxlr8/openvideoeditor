// The editor panels' text goes through the localization runtime (add-preferences-i18n-and-keymaps task 4.1): in the
// en-XA pseudo-locale no plain English is left in the side panels (Text, Motion, Captions, Transcript, Transitions,
// Effects, Audio with Speakers and Duck, Layout, Exports), the History panel with its versions, the effect, transition
// and colour editors, the Code tab, word styles, markers, keyframe lanes and timeline tabs. Allowed: what is not
// interface text — the project's own names and words, the catalogues the core sends (effects, transitions, looks,
// layouts, caption styles, motion templates, fonts), the built-in presets of edit.ts, timecodes and numbers.
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { App } from "./App";
import type { ItemView_Serialize, MarkerView_Serialize, ProjectView_Serialize } from "./bindings";
import { commands } from "./bridge";
import { denoiseChipText } from "./DenoiseSection";
import { ASPECTS, LOOK_PRESETS, TEXT_PRESETS } from "./edit";
import { ColorGradeEditor, EffectStackEditor, ShaderEditor, TransitionEditor } from "./FxControls";
import type { FxCatalog } from "./fx";
import catalogText from "./fx-catalog.json?raw";
import { setLanguage } from "./i18n";
import { KeyframeLanes } from "./KeyframeLanes";
import { MarkerLane, MarkerPopover } from "./MarkerLane";
import { CodeTab } from "./Motion";
import { loadTemplates } from "./motionModel";
import { MOCK_FONTS } from "./motionMock";
import { WordStyles } from "./WordStyles";

afterEach(() => setLanguage("en"));

/** Visible text and the text people meet as titles, placeholders and labels. */
function texts(root: HTMLElement): string[] {
  const out: string[] = [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    // Code, a diff and text being typed are not interface text.
    if (!n.parentElement?.closest("code, pre, textarea")) out.push(n.textContent ?? "");
  }
  for (const el of root.querySelectorAll("[title], [placeholder], [aria-label], [alt], optgroup[label]")) {
    for (const a of ["title", "placeholder", "aria-label", "alt", "label"]) {
      const v = el.getAttribute(a);
      if (v) out.push(v);
    }
  }
  return out.map((s) => s.trim()).filter((s) => /[A-Za-z]{2,}/.test(s));
}

/** Strings left as plain English: no bracket (a message cut around an element keeps one of its brackets). */
const plain = (root: HTMLElement, allowed: Set<string>) => texts(root).filter((s) => !allowed.has(s) && !/[[\]]/.test(s));

const catalog = JSON.parse(catalogText) as FxCatalog;

/** A parameter's label, as the editors derive it from the core's contract. */
const paramLabel = (name: string) => name.replace(/([A-Z])/g, " $1").replace(/^./, (c) => c.toUpperCase());

async function view(): Promise<ProjectView_Serialize> {
  const v = await commands.projectView();
  if (v.status !== "ok" || !v.data) throw new Error("no project");
  return v.data;
}

/** Names and data that are not interface text. */
async function notText(): Promise<Set<string>> {
  const out: (string | null | undefined)[] = ["Aa", "OpenVideoEditor"];
  for (const e of catalog.effects) out.push(e.label, e.id, ...e.params.map((p) => paramLabel(p.name)));
  for (const x of catalog.transitions) out.push(x.label);
  for (const l of catalog.luts) out.push(l.label);
  for (const l of catalog.layouts) out.push(l.label);
  out.push(...catalog.easings, ...catalog.directions);
  for (const p of TEXT_PRESETS) out.push(p.label, p.sample);
  for (const l of LOOK_PRESETS) out.push(l.label);
  for (const a of ASPECTS) out.push(a.label, a.hint);
  for (const p of JSON.parse(await commands.captionPresets()) as { label: string; position: string }[]) out.push(p.label);
  const models = await commands.captionModels();
  if (models.status === "ok") for (const m of models.data) out.push(m.label);
  for (const m of await loadTemplates()) out.push(m.name, m.description, ...m.props.map((p) => p.label));
  for (const f of MOCK_FONTS) out.push(f.family, f.category);
  const v = await commands.projectView();
  if (v.status === "ok" && v.data) {
    for (const i of v.data.items) out.push(i.name, i.text);
    for (const m of v.data.media) out.push(m.name);
    for (const k of v.data.tracks) out.push(k.name);
    for (const k of v.data.timelines ?? []) out.push(k.name);
    const words = await commands.transcriptQuery("get_transcript", "{}");
    if (words.status === "ok") for (const w of (JSON.parse(words.data) as { words: { text: string }[] }).words) out.push(w.text);
    const history = await commands.projectHistory();
    if (history.status === "ok")
      for (const r of history.data)
        // A change's date and time are shown in the system's format, not as text.
        out.push(r.who, r.client, r.summary[0]?.toUpperCase() + r.summary.slice(1), new Date(r.time ?? 0).toLocaleString());
  }
  return new Set(out.filter((s): s is string => !!s));
}

async function editorWithClipSelected() {
  render(<App />);
  fireEvent.click(screen.getByTestId("home-open"));
  await screen.findByTestId("editor");
  await waitFor(() => expect(screen.getAllByTestId("clip").length).toBe(1));
  fireEvent.pointerDown(screen.getAllByTestId("clip")[0], { button: 0, clientX: 300 });
  fireEvent.pointerUp(window);
  // The editor applies the language preference when it loads; the pseudo-locale goes on after that.
  act(() => setLanguage("en-XA"));
}

const PANELS: [string, string][] = [
  ["text", "panel-text"],
  ["motion", "motion-blank"],
  ["captions", "caption-auto"],
  ["transcript", "transcript-words"],
  ["transitions", "transition-none"],
  ["effects", "effects-search"],
  ["audio", "speakers"],
  ["layout", "layout-none"],
  ["exports", "exports-panel"],
];

describe("the editor panels in the en-XA pseudo-locale", () => {
  it.each(PANELS)("shows no plain English text in the %s panel", async (id, ready) => {
    await editorWithClipSelected();
    const allowed = await notText();
    fireEvent.click(screen.getByTestId(`rail-${id}`));
    await screen.findByTestId(ready);
    if (id === "audio") fireEvent.click(screen.getByTestId("audio-duck-open"));
    await waitFor(() => expect(plain(screen.getByTestId(`panel-${id}`), allowed)).toEqual([]));
  });

  it("shows no plain English in the timeline tabs and the History panel", async () => {
    await editorWithClipSelected();
    const allowed = await notText();
    expect(plain(screen.getByTestId("timeline-tabs"), allowed)).toEqual([]);
    fireEvent.click(screen.getByTestId("history"));
    const panel = await screen.findByTestId("history-panel");
    await screen.findAllByTestId("history-row");
    fireEvent.change(screen.getByTestId("version-name"), { target: { value: "client v2" } });
    fireEvent.click(screen.getByTestId("version-save"));
    fireEvent.click(await screen.findByTestId("version-compare"));
    await screen.findByTestId("version-changes");
    fireEvent.click(screen.getAllByTestId("history-row")[0]);
    allowed.add("client v2");
    await waitFor(() => expect(plain(panel, allowed)).toEqual([]));
  });
});

describe("the editors and lanes in the en-XA pseudo-locale", () => {
  const allowed = () => notText();

  it("effect stack, shader, transition and colour editors", async () => {
    const names = await allowed();
    setLanguage("en-XA");
    const set = () => {};
    const { container } = render(
      <div>
        <EffectStackEditor
          catalog={catalog}
          fields={{ effects: [{ id: "e1", type: "chroma-key", amount: 1 }, { id: "e2", type: "duotone", enabled: false }] }}
          set={set}
          sampling={{ itemId: "i1", time: 0 }}
        />
        <ShaderEditor catalog={catalog} fields={{ shaderComposition: { template: "duotone", region: "subject" } }} set={set} />
        <TransitionEditor
          catalog={catalog}
          fields={{ transitionIn: { type: catalog.transitions.find((x) => x.directional)?.id ?? "push", duration: 0.5 } }}
          field="transitionIn"
          title="[Îñ]"
          set={set}
          unset={() => {}}
        />
        <ColorGradeEditor catalog={catalog} itemId="i1" fields={{ colorGrade: { lut: { file: "/looks/warm.cube" } } }} playhead={1} set={set} onEdit={() => {}} />
      </div>,
    );
    expect(plain(container, names)).toEqual([]);
  });

  it("the Code tab, word styles, markers and keyframe lanes", async () => {
    const names = await allowed();
    setLanguage("en-XA");
    const project = await view();
    const item = { ...project.items[0], kind: "code" };
    const marker = { id: "m1", name: "Intro", note: "Tighten", color: "red", status: "review", assignee: "Ana", at: 1, dur: 0 } as MarkerView_Serialize;
    const keyed = {
      ...project.items[0],
      keyframes: [{ property: "opacity", easing: "linear", keys: [{ time: 0, value: 1, easing: null }, { time: 1, value: 0, easing: "hold" }] }],
    } as unknown as ItemView_Serialize;
    const { container } = render(
      <div>
        <CodeTab project={project} item={item} detail={{ codeComposition: { source: "export default () => null;", props: {} } }} set={() => {}} />
        <WordStyles detail={{ captionText: "Make it big" }} set={() => {}} />
        <MarkerLane markers={[marker]} pps={50} headerW={100} onEdit={() => {}} onSeek={() => {}} />
        <MarkerPopover marker={marker} left={0} onEdit={() => {}} onClose={() => {}} />
        <KeyframeLanes items={[keyed]} pps={50} headerW={100} onEdit={() => {}} />
      </div>,
    );
    fireEvent.click(screen.getByTestId("word-1"));
    await screen.findByTestId("code-status");
    for (const s of ["Make", "it", "big", "Intro", "Tighten", "Ana"]) names.add(s);
    expect(plain(container, names)).toEqual([]);
  });

  it("the denoise chip's every state", () => {
    setLanguage("en-XA");
    const states: Parameters<typeof denoiseChipText>[0][] = [
      { state: "ready", progress: null, error: null },
      { state: "cleaning", progress: 0.5, error: null },
      { state: "cleaning", progress: null, error: null },
      { state: "waiting", progress: null, error: null },
      { state: "failed", progress: null, error: null },
      { state: "failed", progress: null, error: "disk full" },
      { state: "unavailable", progress: null, error: null },
    ];
    for (const s of states) expect(denoiseChipText(s)).toMatch(/^\[/);
  });
});
