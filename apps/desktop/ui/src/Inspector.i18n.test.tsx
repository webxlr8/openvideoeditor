// The inspector, timeline and viewer text goes through the localization runtime (add-preferences-i18n-and-keymaps
// task 4.1): in the en-XA pseudo-locale no plain English is left in the inspector (each tab, for a video, a text, an
// audio and a caption clip), the timeline with a clip selected and its menus, the meters, the viewer with its toolbar
// and guides, the transport bar and the Generate panel. Allowed: what is not interface text — the project's own
// names, the catalogues the core sends (effects, transitions, looks, layouts, caption styles, AI actions, generation
// models), fonts, timecodes, numbers and key names.
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { App } from "./App";
import { loadClipActions } from "./ai/aiActions";
import type { ProjectView_Serialize } from "./bindings";
import { commands } from "./bridge";
import type { FxCatalog } from "./fx";
import catalogText from "./fx-catalog.json?raw";
import { setLanguage } from "./i18n";
import { Inspector } from "./Inspector";
import { MOCK_FONTS } from "./motionMock";
import { DEFAULT_PRESETS } from "./overlay/guides";

afterEach(() => setLanguage("en"));

/** Visible text and the text people meet as titles, placeholders and labels. */
function texts(root: HTMLElement): string[] {
  const out: string[] = [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    // Code, text being typed and key names are not interface text.
    if (!n.parentElement?.closest("code, pre, textarea, kbd")) out.push(n.textContent ?? "");
  }
  for (const el of root.querySelectorAll("[title], [placeholder], [aria-label], [alt], optgroup[label]")) {
    for (const a of ["title", "placeholder", "aria-label", "alt", "label"]) {
      const v = el.getAttribute(a);
      if (v) out.push(v);
    }
  }
  return out.map((s) => s.trim()).filter((s) => /[A-Za-z]{2,}/.test(s));
}

/** A clip's tooltip on the timeline: its name and its times. */
const clipTitle = (s: string, allowed: Set<string>) => {
  const m = /^(.+) · [\d:.]+–[\d:.]+$/.exec(s);
  return !!m && allowed.has(m[1]);
};

/** Strings left as plain English: no bracket (a message cut around an element keeps one of its brackets). */
const plain = (root: HTMLElement, allowed: Set<string>) =>
  texts(root).filter((s) => !allowed.has(s) && !/[[\]]/.test(s) && !clipTitle(s, allowed));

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
  // The product name, and the pixel unit beside a field (a symbol, like "s", "%" and "°").
  const out: (string | null | undefined)[] = ["OpenVideoEditor", "px"];
  for (const e of catalog.effects) out.push(e.label, e.id, ...e.params.map((p) => paramLabel(p.name)));
  for (const x of catalog.transitions) out.push(x.label);
  for (const l of catalog.luts) out.push(l.label);
  for (const l of catalog.layouts) out.push(l.label);
  out.push(...catalog.easings, ...catalog.directions);
  for (const p of JSON.parse(await commands.captionPresets()) as { label: string }[]) out.push(p.label);
  for (const f of MOCK_FONTS) out.push(f.family, f.category);
  // The built-in platform zones are named like any zone the person adds: data, kept in their preferences.
  for (const z of DEFAULT_PRESETS) out.push(z.name);
  const generation = JSON.parse(await commands.generationCatalog()) as {
    models: { label: string; settings?: { label: string }[] }[];
    keys: { label: string; keyUrl: string; usedFor?: string }[];
  };
  for (const m of generation.models) out.push(m.label, ...(m.settings ?? []).map((s) => s.label));
  // Provider names, their key pages and what they are used for come from the native side.
  for (const k of generation.keys) out.push(k.label, k.keyUrl, k.usedFor);
  const v = await commands.projectView();
  if (v.status === "ok" && v.data) {
    out.push(v.data.name);
    for (const i of v.data.items) {
      out.push(i.name, i.text);
      for (const a of await loadClipActions(i.id)) out.push(a.label, a.reason);
    }
    for (const m of v.data.media) out.push(m.name);
    for (const k of v.data.tracks) out.push(k.name, k.member?.label);
    for (const k of v.data.timelines ?? []) out.push(k.name);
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

/** Each tab, and what shows once its detail is loaded. */
const TABS: Record<string, [string, string][]> = {
  video: [
    ["general", "insp-transitionIn-editor"],
    ["color", "insp-exposure"],
    ["effects", "fx-stack"],
    ["audio", "insp-volume"],
  ],
  text: [
    ["text", "insp-text"],
    ["general", "insp-transitionIn-editor"],
  ],
  audio: [
    ["audio", "insp-volume"],
    ["general", "insp-transitionIn-editor"],
  ],
  caption: [
    ["caption", "insp-caption-style"],
    ["general", "insp-transitionIn-editor"],
  ],
};

describe("the inspector in the en-XA pseudo-locale", () => {
  it.each(Object.keys(TABS))("shows no plain English on any tab of a %s clip", async (kind) => {
    // A project is open (from Home), then the inspector shows the first item as a clip of this kind.
    render(<App />);
    fireEvent.click(screen.getByTestId("home-open"));
    await screen.findByTestId("editor");
    cleanup();
    const allowed = await notText();
    const project = await view();
    const item = { ...project.items[0], kind };
    setLanguage("en-XA");
    render(<Inspector project={project} item={item} onEdit={() => {}} onClose={() => {}} onCollapse={() => {}} />);
    const root = screen.getByTestId("inspector");
    for (const [tab, ready] of TABS[kind]) {
      fireEvent.click(screen.getByTestId(`insp-tab-${tab}`));
      await screen.findByTestId(ready);
      await waitFor(() => expect(plain(root, allowed)).toEqual([]));
    }
  });
});

describe("the timeline, meters, viewer and transport in the en-XA pseudo-locale", () => {
  it("shows no plain English in the timeline with a clip selected, nor in its menus", async () => {
    await editorWithClipSelected();
    const allowed = await notText();
    const timeline = screen.getByTestId("timeline");
    await waitFor(() => expect(plain(timeline, allowed)).toEqual([]));
    fireEvent.contextMenu(screen.getAllByTestId("clip")[0], { clientX: 300, clientY: 300 });
    expect(plain(await screen.findByTestId("clip-menu"), allowed)).toEqual([]);
    fireEvent.keyDown(window, { key: "Escape" });
    fireEvent.contextMenu(screen.getByTestId(`lane-${(await view()).tracks[0].name}`), { clientX: 900, clientY: 300 });
    expect(plain(await screen.findByTestId("clip-menu"), allowed)).toEqual([]);
  });

  it("shows no plain English in the meters, the viewer with its guides, and the transport bar", async () => {
    await editorWithClipSelected();
    const allowed = await notText();
    expect(plain(screen.getByTestId("meters"), allowed)).toEqual([]);
    fireEvent.click(screen.getByTestId("guides-button"));
    fireEvent.click(await screen.findByTestId("guides-edit-presets"));
    fireEvent.click(screen.getByTestId("viewer-zoom-button"));
    await waitFor(() => expect(plain(screen.getByTestId("viewer-area"), allowed)).toEqual([]));
    expect(plain(screen.getByTestId("transport"), allowed)).toEqual([]);
    expect(plain(screen.getByTestId("rail-media").closest("nav") as HTMLElement, allowed)).toEqual([]);
  });

  it("shows no plain English in the Generate panel", async () => {
    await editorWithClipSelected();
    const allowed = await notText();
    fireEvent.click(screen.getByTestId("rail-generate"));
    const panel = await screen.findByTestId("generate-panel");
    for (const kind of ["image", "video", "voice", "music", "sfx"]) {
      fireEvent.click(screen.getByTestId(`gen-kind-${kind}`));
      await waitFor(() => expect(plain(panel, allowed)).toEqual([]));
    }
  });
});
