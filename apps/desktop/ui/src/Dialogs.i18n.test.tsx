// The dialogs, onboarding, menus, the error card and the templates go through the localization runtime
// (add-preferences-i18n-and-keymaps task 4.1): in the en-XA pseudo-locale no plain English is left in the export
// dialog (each kind, the carry-over report and a queued job), the range dialog, the AI action card, the background
// tasks popover, the spend card, the feedback dialogs, the release notes, the error card, the welcome, the checklist,
// the chat's starters, menus and reasoning, the keyboard shortcuts, and the Templates page with its dialogs.
// Allowed: what is not interface text — the core's and the native side's data (presets, codecs, formats, editors,
// job and task details, agents' reports, release notes), the project's names, requests that go to the assistant as
// written, the product name, and key names.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { AiActionHost } from "./ai/AiActionHost";
import { askAiAction, loadClipActions } from "./ai/aiActions";
import type { FeedbackDraft_Serialize, TasksView_Serialize, TimelineExportReport } from "./bindings";
import { commands } from "./bridge";
import { AskAssistant } from "./chat/AskAssistant";
import { ComposerMenu } from "./chat/ComposerMenu";
import { Reasoning } from "./chat/Reasoning";
import { TemplateIntake } from "./chat/TemplateIntake";
import { ErrorBoundary } from "./ErrorBoundary";
import { CarryOverList, ExportDialog, RangeMediaDialog } from "./ExportDialog";
import { FeedbackQueue } from "./feedback/FeedbackQueue";
import { Home } from "./Home";
import { setLanguage, t } from "./i18n";
import { Checklist } from "./onboarding/Checklist";
import { HelpMenu } from "./onboarding/HelpMenu";
import { STARTERS, StarterPrompts } from "./onboarding/StarterPrompts";
import { Welcome } from "./onboarding/Welcome";
import { RELEASE_NOTES } from "./releaseNotes";
import { Shortcuts } from "./Shortcuts";
import { SpendCards } from "./spend/SpendCard";
import { FeedbackDialog, WhatsNew } from "./Support";
import { TasksButton } from "./tasks/TasksPopover";
import { PROJECT_TEMPLATES } from "./templates";

afterEach(() => {
  setLanguage("en");
  vi.restoreAllMocks();
});

const noop = () => {};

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

/** A project is open (from Home), as the dialogs that work on it expect; the window is then taken down. */
async function openProject() {
  render(<App />);
  fireEvent.click(screen.getByTestId("home-open"));
  await screen.findByTestId("editor");
  cleanup();
  const v = await commands.projectView();
  if (v.status !== "ok" || !v.data) throw new Error("no project");
  return v.data;
}

describe("the export dialogs in the en-XA pseudo-locale", () => {
  it("shows no plain English in the media, timeline and package tabs, the report and a finished job", async () => {
    await openProject();
    const options = await commands.exportOptions();
    const targets = await commands.fcpxmlTargets();
    const edl = await commands.exportTimeline("edl", 30, null, null, null, true);
    const allowed = strings([options.status === "ok" ? options.data : null, targets, edl]);
    for (const f of ["FCPXML", "XML", "EDL", "OTIO"]) allowed.add(f);
    setLanguage("en-XA");
    render(<ExportDialog projectName="Lisbon trip" onClose={noop} onError={noop} />);
    const root = screen.getByTestId("export-dialog");

    // Media file: presets, sound only, loudness, the range with its fields, Advanced, the destination.
    await screen.findByTestId("export-presets");
    fireEvent.click(screen.getByTestId("export-range-part"));
    const summary = await screen.findByTestId("export-summary");
    await waitFor(() => expect(summary.textContent).not.toBe(""));
    allowed.add(summary.textContent ?? "");
    expect(plain(root, allowed)).toEqual([]);

    // Timeline for another editor, each format's note, then the saved file.
    fireEvent.click(screen.getByTestId("export-kind-timeline"));
    await screen.findByTestId("timeline-targets");
    for (const f of ["FCPXML", "XML", "EDL", "OTIO"]) {
      fireEvent.click(within(screen.getByTestId("timeline-formats")).getByText(f));
      expect(plain(root, allowed)).toEqual([]);
    }
    fireEvent.click(within(screen.getByTestId("timeline-formats")).getByText("FCPXML"));
    fireEvent.click(screen.getByTestId("timeline-export-start"));
    const saved = await screen.findByTestId("timeline-export-done");
    allowed.add(saved.querySelector("strong")?.textContent ?? "");
    expect(plain(root, allowed)).toEqual([]);
  });

  it("shows no plain English in what a timeline file won't carry over", () => {
    const report: TimelineExportReport = {
      omitted: [{ kind: "titles", count: 1, reason: "an EDL has no titles" }],
      notCarried: ["effects", "speed ramps"],
      lost: [{ property: "effects", count: 4, items: ["Street", "Market", "Pier"] }],
    };
    // The core names what is left out and why (the dialog capitalises the names).
    const allowed = new Set(["Titles", "an EDL has no titles", "Effects", "Speed ramps"]);
    setLanguage("en-XA");
    render(<CarryOverList report={report} />);
    expect(plain(screen.getByTestId("timeline-report"), allowed)).toEqual([]);
  });

  it("shows no plain English in the package tab and the job it queues", async () => {
    await openProject();
    setLanguage("en-XA");
    render(<ExportDialog projectName="Lisbon trip" onClose={noop} onError={noop} />);
    const root = screen.getByTestId("export-dialog");
    fireEvent.click(await screen.findByTestId("export-kind-package"));
    fireEvent.click(screen.getByTestId("package-trimToUsed"));
    expect(plain(root, new Set())).toEqual([]);
    fireEvent.click(screen.getByTestId("package-start"));
    await screen.findByTestId("package-report", {}, { timeout: 3000 });
    const jobs = await commands.exportJobs();
    const allowed = strings(jobs.status === "ok" ? jobs.data : null);
    expect(plain(root, allowed)).toEqual([]);
  });

  it("shows no plain English when rendering a range in place", async () => {
    const project = await openProject();
    setLanguage("en-XA");
    const end = Math.min(2, project.items[0]?.end ?? 2);
    render(<RangeMediaDialog start={0} end={end} replace onClose={noop} onError={noop} />);
    const root = screen.getByTestId("range-media-dialog");
    expect(plain(root, new Set())).toEqual([]);
    fireEvent.click(screen.getByTestId("range-confirm"));
    const done = await screen.findByTestId("range-done");
    const allowed = new Set([done.querySelector("strong")?.textContent ?? ""]);
    for (const s of done.querySelectorAll(".muted")) allowed.add((s.textContent ?? "").replace(/^\s*·\s*/, ""));
    expect(plain(root, allowed)).toEqual([]);
  });
});

describe("the other dialogs in the en-XA pseudo-locale", () => {
  it("shows no plain English on the AI action card, for an action and for voice cloning", async () => {
    const project = await openProject();
    const video = project.items.find((i) => i.kind === "video") ?? project.items[0];
    await commands.setProviderKey("fal", "fal-key-0123456789abcdef");
    const actions = await loadClipActions(video.id);
    const upscale = actions.find((a) => a.kind === "upscale");
    if (!upscale) throw new Error("no upscale action");
    const allowed = strings([actions, video.name]);
    setLanguage("en-XA");
    render(<AiActionHost onError={noop} />);
    act(() => askAiAction({ itemId: video.id, itemName: video.name ?? "", action: upscale, audio: [] }));
    await screen.findByTestId("ai-estimate");
    fireEvent.click(screen.getByTestId("ai-start"));
    expect(plain(screen.getByTestId("ai-action-card"), allowed)).toEqual([]);
    const clone = { kind: "voiceclone", label: "Clone this voice", available: true, models: [] };
    allowed.add(clone.label);
    act(() => askAiAction({ itemId: video.id, itemName: video.name ?? "", action: clone, audio: [] }));
    await screen.findByTestId("ai-clone-name");
    expect(plain(screen.getByTestId("ai-action-card"), allowed)).toEqual([]);
  });

  it("shows no plain English in the background tasks popover", async () => {
    const tasks: TasksView_Serialize = {
      tasks: [
        {
          id: 1,
          kind: "skim",
          label: "Skim sheet: clip1.mov",
          project: "/lib/Demo.ove",
          priority: "derivative",
          state: "running",
          pauseReason: null,
          progress: 0.4,
          runningAlone: true,
        },
        {
          id: 2,
          kind: "skim",
          label: "Skim sheet: clip2.mov",
          project: "/lib/Demo.ove",
          priority: "derivative",
          state: "paused",
          pauseReason: "battery",
          progress: null,
          runningAlone: false,
        },
      ],
      paused: [{ reason: "battery", label: "on battery" }],
      runAnyway: ["thermal"],
    };
    const allowed = strings(tasks);
    setLanguage("en-XA");
    render(<TasksButton onError={noop} exports={{ count: 2, onOpen: noop }} />);
    act(() => window.__oveMock!.setTasks(structuredClone(tasks)));
    fireEvent.click(await screen.findByTestId("tasks-button"));
    const root = screen.getByTestId("tasks-popover").parentElement as HTMLElement;
    expect(plain(root, allowed)).toEqual([]);
  });

  it("shows no plain English on an agent's price card", async () => {
    setLanguage("en-XA");
    render(<SpendCards />);
    const text = "stand-in agent asks to spend about $0.025 on your fal.ai account.";
    act(() => window.__oveMock!.requestSpend({ quoteId: "q_1", estimateUsd: 0.025, text }));
    act(() => window.__oveMock!.requestSpend({ quoteId: "q_2", estimateUsd: 0.4, text }));
    const card = await screen.findByTestId("spend-card");
    expect(plain(card, new Set([text]))).toEqual([]);
  });

  it("shows no plain English in Help → Feedback, Send feedback and the release notes", async () => {
    const draft: FeedbackDraft_Serialize = {
      id: "fb_1",
      createdAt: 1_700_000_000_000,
      category: "bug",
      severity: "medium",
      summary: "Export stops at 99% on a long project",
      from: "stand-in agent",
      recentTools: ["print_timeline", "apply_timeline"],
      lastError: "edit.anchor",
      edited: true,
      report: "[bug · medium] Export stops at 99% on a long project\n",
    };
    window.__oveMock!.feedbackDrafts = [draft];
    try {
      const allowed = strings([draft, `${draft.category} · ${draft.severity}`, `${draft.from}: ${draft.summary}`]);
      setLanguage("en-XA");
      render(<FeedbackQueue onClose={noop} onError={noop} />);
      await screen.findByTestId("feedback-draft");
      expect(plain(screen.getByTestId("feedback-queue"), allowed)).toEqual([]);
      cleanup();

      render(<FeedbackDialog onClose={noop} onError={noop} />);
      await screen.findByTestId(`feedback-use-draft-${draft.id}`);
      expect(plain(screen.getByTestId("feedback-dialog"), allowed)).toEqual([]);
      cleanup();

      const notes = strings(RELEASE_NOTES);
      for (const h of [...RELEASE_NOTES.highlights, ...RELEASE_NOTES.limitations]) notes.add(`${h.title}.`);
      render(<WhatsNew onClose={noop} />);
      expect(plain(screen.getByTestId("whats-new"), notes)).toEqual([]);
    } finally {
      window.__oveMock!.feedbackDrafts = [];
    }
  });

  it("shows no plain English on the error card", () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const Broken = () => {
      throw new Error("bad item data");
    };
    setLanguage("en-XA");
    render(
      <>
        <ErrorBoundary region={t("errorCard.region.timeline")} onClose={noop}>
          <Broken />
        </ErrorBoundary>
        <ErrorBoundary region="OpenVideoEditor" reloadLabel="errorCard.reloadWindow">
          <Broken />
        </ErrorBoundary>
      </>,
    );
    for (const card of screen.getAllByTestId("region-error"))
      expect(plain(card, new Set(["OpenVideoEditor", "bad item data"]))).toEqual([]);
  });
});

describe("onboarding, menus and the chat in the en-XA pseudo-locale", () => {
  it("shows no plain English on any screen of the welcome", async () => {
    window.__oveMock!.localAgents = ["claude"];
    // The agents' names and makers, and the letters of the API key's icon.
    const agents = strings([await commands.detectAgents(), "API"]);
    setLanguage("en-XA");
    render(<Welcome onFinish={noop} onSkip={noop} />);
    const root = screen.getByTestId("welcome");
    expect(plain(root, agents)).toEqual([]);
    fireEvent.click(screen.getByTestId("welcome-next"));
    await screen.findByTestId("assistant-claude");
    expect(plain(root, agents)).toEqual([]);
    fireEvent.click(screen.getByTestId("welcome-next"));
    expect(plain(root, agents)).toEqual([]);
    window.__oveMock!.localAgents = [];
  });

  it("shows no plain English in the checklist, the starters, the menus and the shortcuts", () => {
    setLanguage("en-XA");
    const { container } = render(
      <>
        <Checklist done={["import"]} onClose={noop} />
        <Checklist done={["import", "cut", "title", "captions", "export"]} onClose={noop} />
        <StarterPrompts onPick={noop} />
        <AskAssistant panel="captions" project={null} selection={[]} />
        <HelpMenu variant="nav" onShortcuts={noop} />
        <ComposerMenu testId="slash-menu" title="/" rows={[]} active={0} onPick={noop} />
        <Reasoning text="Looking at the timeline" started={Date.now()} />
        <Reasoning text="Looking at the timeline" started={Date.now() - 4000} ended={Date.now()} />
        <Reasoning text="Looking at the timeline" />
        <Shortcuts onClose={noop} />
      </>,
    );
    fireEvent.click(screen.getByTestId("starter-what"));
    fireEvent.click(screen.getByTestId("ask-captions-button"));
    fireEvent.click(screen.getByTestId("help"));
    // The starters and the reasoning's first line go to and come from the assistant as written.
    const allowed = new Set([...STARTERS.map((s) => s.trim()), "Looking at the timeline"]);
    expect(plain(container, allowed)).toEqual([]);
  });
});

describe("the templates in the en-XA pseudo-locale", () => {
  it("shows no plain English on the Templates page, in a template's dialog or in the chat's template dialog", () => {
    setLanguage("en-XA");
    render(<Home projects={[]} onOpenFile={noop} onBlank={noop} onOpenProject={noop} onPrompt={noop} />);
    fireEvent.click(screen.getByTestId("nav-templates"));
    const page = screen.getByTestId("templates-page");
    const allowed = new Set(["OpenVideoEditor"]);
    expect(plain(page, allowed)).toEqual([]);
    for (const tpl of PROJECT_TEMPLATES) {
      fireEvent.click(screen.getByTestId(`template-${tpl.id}`));
      const dialog = screen.getByTestId("template-dialog");
      fireEvent.click(screen.getByTestId("template-start"));
      expect(plain(dialog, allowed), tpl.id).toEqual([]);
      fireEvent.click(within(dialog).getAllByRole("button")[0]);
    }
    cleanup();

    const explainer = PROJECT_TEMPLATES.find((x) => x.generation) ?? PROJECT_TEMPLATES[0];
    render(<TemplateIntake template={explainer} onClose={noop} onDone={noop} />);
    fireEvent.click(screen.getByTestId("intake-done"));
    expect(plain(screen.getByTestId("template-intake"), allowed)).toEqual([]);
  });
});
