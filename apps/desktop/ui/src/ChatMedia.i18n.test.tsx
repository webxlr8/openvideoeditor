// The chat panel, the no-key card, the media panel, stock search and the timeline's agent activity go through the
// localization runtime (add-preferences-i18n-and-keymaps task 4.1): in the en-XA pseudo-locale no plain English is
// left in the chat (empty, through an installed agent, asking for a sign-in, with a finished turn, a question, the
// history menu, the `/` menu and the @ menu), the no-key card and the key form, the media panel (empty, with media,
// the install offer and search results), stock search (without a key, with results and after adding) and the
// activity badges. Allowed: what is not interface text — the project's names and texts, the agent's and the
// assistant's own words and tool reports, data from the native side (models, agents, skills, the search index, stock
// authors and descriptions), and the product name.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { ActivityLayer } from "./activity/ActivityLayer";
import { App } from "./App";
import type { MediaIndexStatus, ProjectView_Serialize } from "./bindings";
import { commands } from "./bridge";
import { ChatPanel } from "./ChatPanel";
import { loadCatalog } from "./Generate";
import { formatIn, setLanguage } from "./i18n";
import { MediaPanel } from "./media/MediaPanel";
import { StockSearch } from "./media/StockSearch";
import { STARTERS } from "./onboarding/StarterPrompts";

const mock = () => window.__oveMock!;
const noop = () => {};

afterEach(() => {
  setLanguage("en");
  const agent = mock().agent;
  agent.hasKey = true;
  agent.stepMs = 120;
  agent.ask = false;
  agent.needsSignIn = false;
  mock().localAgents = [];
  mock().onboarding.assistant = null;
});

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

/** Strings left as plain English: no bracket (a message cut around an element keeps one of its brackets). */
const plain = (root: HTMLElement, allowed: Set<string>) =>
  texts(root).filter((s) => !allowed.has(s) && !/[[\]]/.test(s));

/** Every string in data from the core or the native side (labels, names, summaries): not interface text. */
function strings(data: unknown, out = new Set<string>(["OpenVideoEditor"])): Set<string> {
  if (typeof data === "string") out.add(data.trim());
  else if (Array.isArray(data)) data.forEach((d) => strings(d, out));
  else if (data && typeof data === "object") Object.values(data).forEach((d) => strings(d, out));
  return out;
}

/** The text inside these elements (the assistant's and the agent's own words, tool reports): not interface text. */
function within_(root: HTMLElement, selector: string, out: Set<string>): Set<string> {
  for (const el of root.querySelectorAll<HTMLElement>(selector)) texts(el).forEach((s) => out.add(s));
  return out;
}

/** A project is open (the sample from Home, or a blank one), as the panels expect; the window is then taken down. */
async function openProject(button: "home-open" | "home-blank" = "home-open"): Promise<ProjectView_Serialize> {
  render(<App />);
  fireEvent.click(screen.getByTestId(button));
  await screen.findByTestId("editor");
  cleanup();
  const v = await commands.projectView();
  if (v.status !== "ok" || !v.data) throw new Error("no project");
  return v.data;
}

/** The agents' and models' names (the model picker shows a Claude model without "Claude "), the letters of the API
 * key's icon, and the starters (requests that go to the assistant as written). */
async function agentData(): Promise<Set<string>> {
  const status = await commands.agentStatus();
  const agents = await commands.detectAgents();
  const models = status.status === "ok" ? status.data.models.map((m) => m.label.replace(/^Claude /, "")) : [];
  return strings([status.status === "ok" ? status.data : null, agents, models, "API", STARTERS]);
}

describe("the chat in the en-XA pseudo-locale", () => {
  it("shows no plain English when empty, through an installed agent and asking for a sign-in", async () => {
    const project = await openProject("home-blank");
    const allowed = strings(project, await agentData());
    setLanguage("en-XA");
    render(<ChatPanel onClose={noop} project={project} />);
    const chat = screen.getByTestId("chat");
    await screen.findByTestId("starter-what");
    expect(plain(chat, allowed)).toEqual([]);
    cleanup();

    mock().agent.hasKey = false;
    mock().localAgents = ["claude"];
    mock().onboarding.assistant = "claude";
    mock().agent.needsSignIn = true;
    const local = await agentData();
    render(<ChatPanel onClose={noop} project={project} />);
    await screen.findByTestId("chat-agent-note");
    await screen.findByTestId("chat-sign-in-terminal");
    fireEvent.click(screen.getByTestId("agent-picker-button"));
    expect(plain(screen.getByTestId("chat"), local)).toEqual([]);
  });

  it("shows no plain English in the no-key card and the key form", async () => {
    const project = await openProject("home-blank");
    mock().agent.hasKey = false;
    mock().localAgents = ["claude"];
    const allowed = await agentData();
    setLanguage("en-XA");
    render(<ChatPanel onClose={noop} project={project} />);
    const card = await screen.findByTestId("agents-card");
    await screen.findByTestId("chat-here-claude");
    expect(plain(screen.getByTestId("chat"), allowed)).toEqual([]);
    fireEvent.click(within(card).getByTestId("use-api-key"));
    await screen.findByTestId("key-card");
    // The key field's placeholder is the start of an Anthropic key, not a word.
    allowed.add("sk-ant-…");
    expect(plain(screen.getByTestId("chat"), allowed)).toEqual([]);
  });

  it("shows no plain English in a finished turn, a question, the history and the composer's menus", async () => {
    const project = await openProject("home-blank");
    mock().agent.stepMs = 5;
    mock().agent.ask = true;
    const allowed = strings(project, await agentData());
    setLanguage("en-XA");
    render(<ChatPanel onClose={noop} project={project} />);
    const chat = screen.getByTestId("chat");
    const composer = await screen.findByTestId("composer");
    fireEvent.change(composer, { target: { value: "Add an opening title" } });
    fireEvent.keyDown(composer, { key: "Enter" });

    // A question from the assistant: its text and choices are its own words.
    const question = await screen.findByTestId("question-card", {}, { timeout: 3000 });
    within_(chat, ".msg-user, .msg-assistant, .tool-chip, .question-card button, .question-text", allowed);
    expect(plain(chat, allowed)).toEqual([]);
    fireEvent.click(within(question).getAllByRole("button")[0]);

    // The finished turn: what changed (shown on the timeline), its usage, the footer and the running totals.
    await screen.findByTestId("turn-review", {}, { timeout: 3000 });
    await screen.findByTestId("turn-usage");
    await screen.findByTestId("chat-usage");
    fireEvent.click(screen.getByTestId("turn-show"));
    within_(chat, ".msg-user, .msg-assistant, .tool-chip, .question-text", allowed);
    expect(plain(chat, allowed)).toEqual([]);
    fireEvent.click(screen.getByTestId("chat-history-button"));
    within_(chat, ".msg-user", allowed);
    expect(plain(chat, allowed)).toEqual([]);
    fireEvent.click(screen.getByTestId("chat-history-button"));

    // The / menu: installed skills (their names are data) and the templates (named in the interface language).
    const skills = await commands.skillsView();
    strings(skills.status === "ok" ? skills.data : null, allowed);
    fireEvent.change(composer, { target: { value: "/" } });
    const slash = await screen.findByTestId("slash-menu");
    await waitFor(() => expect(within(slash).getAllByRole("option").length).toBeGreaterThan(0));
    expect(plain(chat, allowed)).toEqual([]);

    // The @ menu: the project's media and items, with their kinds.
    fireEvent.change(composer, { target: { value: "@" } });
    const mention = await screen.findByTestId("mention-menu");
    fireEvent.click(within(mention).getByTestId("mention-menu-tab-video"));
    fireEvent.click(within(mention).getByTestId("mention-menu-tab-all"));
    expect(plain(chat, allowed)).toEqual([]);
    await waitFor(() => expect(screen.queryByTestId("stop")).toBeNull(), { timeout: 3000 });
  });
});

describe("the media panel and stock search in the en-XA pseudo-locale", () => {
  it("shows no plain English when the project has no media", async () => {
    const project = await openProject("home-blank");
    setLanguage("en-XA");
    render(<MediaPanel project={project} panelProps={null} onImport={noop} onImportTimeline={noop} onPick={noop} />);
    await screen.findByTestId("hint-media");
    expect(plain(screen.getByTestId("media-panel"), new Set())).toEqual([]);
  });

  it("shows no plain English with media, the install offer and search results", async () => {
    const project = await openProject();
    const saved = mock().mediaSearch.status;
    const status: MediaIndexStatus = { ...saved, modelInstalled: false, downloadBytes: 380_000_000 };
    mock().mediaSearch.status = status;
    const first = project.media[0];
    const hit = { media: first.id, name: first.name };
    mock().mediaSearch.result = {
      moments: [{ ...hit, shot: [10, 30], best: 14, in: 12, out: 16, confidence: 0.83, clip: "" }],
      spoken: [{ ...hit, text: "the price is", in: 2.25, out: 3.65, clip: "" }],
      timelines: [{ item: "i1", type: "text", start: 1, end: 3, name: "Harbour title", text: "" }],
      files: [{ ...hit, folder: "Selects", tags: ["boat"] }],
      index: { visual: "ready", indexed: 1, total: 1, untranscribed: 2 },
    };
    try {
      const allowed = strings([project, status, mock().mediaSearch.result]);
      setLanguage("en-XA");
      render(<MediaPanel project={project} panelProps={null} onImport={noop} onImportTimeline={noop} onPick={noop} />);
      const root = screen.getByTestId("media-panel");
      await screen.findAllByTestId("media-card");
      fireEvent.click(await screen.findByTestId("index-pill"));
      await screen.findByTestId("install-offer");
      expect(plain(root, allowed)).toEqual([]);

      fireEvent.change(screen.getByTestId("media-search"), { target: { value: "harbour" } });
      await screen.findByTestId("moment", {}, { timeout: 2000 });
      await screen.findByTestId("untranscribed");
      // The item's kind on a timeline hit comes from the core; a file hit lists its folder and tags.
      allowed.add("text");
      allowed.add("Selects · boat");
      expect(plain(root, allowed)).toEqual([]);

      mock().mediaSearch.result = { ...mock().mediaSearch.result, index: { visual: "notInstalled", downloadBytes: 380_000_000 } };
      fireEvent.click(screen.getByTestId("scope-moments"));
      await screen.findByTestId("moments-not-installed", {}, { timeout: 2000 });
      expect(plain(root, allowed)).toEqual([]);
    } finally {
      mock().mediaSearch.status = saved;
    }
  });

  it("shows no plain English in stock search, without a key, with results and after adding", async () => {
    await openProject();
    await commands.clearProviderKey("pexels");
    // The key entry's provider description and link come from the native side's catalogue.
    const catalog = strings(await loadCatalog());
    setLanguage("en-XA");
    render(<StockSearch onClose={noop} />);
    const root = screen.getByTestId("stock");
    await within(root).findByTestId("key-pexels");
    expect(plain(root, catalog)).toEqual([]);
    cleanup();

    await commands.setProviderKey("pexels", "pexels-test-key-0123456789");
    try {
      render(<StockSearch onClose={noop} />);
      const box = await screen.findByTestId("stock-query");
      fireEvent.change(box, { target: { value: "harbour at dawn" } });
      fireEvent.click(screen.getByTestId("stock-search"));
      await waitFor(() => expect(screen.getAllByTestId("stock-tile").length).toBeGreaterThan(0));
      fireEvent.click(screen.getAllByTestId("stock-tile")[0]);
      // Each tile's photographer and description come from Pexels.
      const stock = screen.getByTestId("stock");
      const allowed = new Set<string>();
      within_(stock, ".stock-by", allowed);
      for (const img of stock.querySelectorAll("img")) allowed.add(img.alt);
      expect(plain(stock, allowed)).toEqual([]);
      fireEvent.click(screen.getByTestId("stock-add"));
      await screen.findByTestId("stock-added");
      expect(plain(stock, allowed)).toEqual([]);
    } finally {
      await commands.clearProviderKey("pexels");
    }
  });
});

describe("the timeline's agent activity in the en-XA pseudo-locale", () => {
  it("shows no plain English on an agent's band and badge", async () => {
    const project = await openProject();
    setLanguage("en-XA");
    const { container } = render(
      <ActivityLayer items={project.items} tracks={project.tracks} x={(s) => s * 10} headerW={100} rowH={40} rulerH={24} />,
    );
    const id = project.items[0].id;
    act(() => {
      mock().activity({ actor: "mcp:s1", name: "Claude Code", kind: "change", ids: [id] });
      mock().activity({ actor: "mcp:s2", name: "Codex", kind: "read", ids: [], start: 1, end: 2 });
    });
    await waitFor(() => expect(screen.getAllByTestId("activity-badge").length).toBe(2));
    expect(plain(container, new Set(["Claude Code", "Codex"]))).toEqual([]);
  });
});

describe("the English of the messages built from parts", () => {
  it("reads as before", () => {
    const imported = (clips: number, tracks: number, media: number, missing: string[]) =>
      formatIn("en", "app.timelineImported", {
        clips,
        tracks,
        media,
        missingCount: missing.length,
        missing: `${missing.slice(0, 3).join(", ")}${missing.length > 3 ? "…" : ""}`,
      });
    expect(imported(1, 1, 0, [])).toBe("Imported 1 clip on 1 track.");
    expect(imported(4, 2, 1, ["a.mov"])).toBe("Imported 4 clips on 2 tracks, 1 new media file. Missing media (placeholders): a.mov");
    expect(imported(4, 2, 3, ["a", "b", "c", "d"])).toBe(
      "Imported 4 clips on 2 tracks, 3 new media files. Missing media (placeholders): a, b, c…",
    );
    const doing = (changes: number, reads: number) => formatIn("en", "activityLayer.doing", { changes, reads });
    expect([doing(2, 0), doing(0, 3), doing(2, 3), doing(0, 0)]).toEqual([
      "changing 2",
      "reading 3",
      "changing 2, reading 3",
      "reading",
    ]);
    expect(formatIn("en", "chatPanel.review.changed", { count: 0 })).toBe("Changed the project");
    expect(formatIn("en", "chatPanel.review.changed", { count: 1 })).toBe("Changed 1 item");
    expect(formatIn("en", "media.untranscribed", { count: 1, transcribe: "Transcribe" })).toBe(
      "1 file is not transcribed. Transcribe",
    );
  });
});
