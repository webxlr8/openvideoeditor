// Fixes from the editor audit before the alpha: each test is one thing a person saw go wrong in the mock-bridge UI.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { commands } from "./bridge";
import { setLanguage } from "./i18n";
import { Inspector } from "./Inspector";
import { shortcutOf } from "./keymap/live";

// Each test opens the whole app; on a busy machine that alone can take longer than the default 5 s.
vi.setConfig({ testTimeout: 20_000 });

async function openEditor() {
  render(<App />);
  fireEvent.click(screen.getByTestId("home-open"));
  await screen.findByTestId("editor");
  await waitFor(() => expect(screen.getAllByTestId("clip").length).toBeGreaterThan(0));
}

describe("agent activity on the timeline", () => {
  it("outlines a changed clip on its own track row, below the ruler and the marker lane", async () => {
    await openEditor();
    const clip = screen.getAllByTestId("clip")[0];
    const rows = [...document.querySelectorAll(".tracks > .track")];
    const row = rows.findIndex((r) => r.contains(clip));
    act(() => window.__oveMock!.activity({ actor: "mcp:s1", name: "Claude Code", kind: "change", ids: [clip.dataset.id!] }));
    const outline = await screen.findByTestId("activity-outline");
    // The ruler is 30 px and the marker lane 22 px; each track row is 41 px and the outline is inset by 2 px.
    expect(parseFloat(outline.style.top)).toBe(30 + 22 + row * 41 + 2);
  });
});

describe("viewer guides menu", () => {
  it("names a new safe zone in the interface language", async () => {
    await openEditor();
    act(() => setLanguage("en-XA"));
    try {
      fireEvent.click(screen.getByTestId("guides-button"));
      fireEvent.click(screen.getByTestId("guides-edit-presets"));
      const before = screen.getAllByTestId(/^guides-preset-name-/).length;
      fireEvent.click(screen.getByTestId("guides-preset-add"));
      const name = await screen.findByTestId<HTMLInputElement>(`guides-preset-name-${before}`);
      expect(name.value).not.toBe("New zone");
      expect(name.value).toMatch(/^\[.*\]$/);
    } finally {
      act(() => setLanguage("en"));
    }
  });

  it("closes on Escape, like the other menus of the viewer", async () => {
    await openEditor();
    fireEvent.click(screen.getByTestId("guides-button"));
    expect(screen.getByTestId("guides-menu")).toBeTruthy();
    fireEvent.keyDown(document, { key: "Escape" });
    expect(screen.queryByTestId("guides-menu")).toBeNull();
  });
});

describe("marker popover", () => {
  it("takes the focus when it opens, closes on Escape and gives the focus back to the marker", async () => {
    await openEditor();
    await commands.markerAdd(1, JSON.stringify({ name: "Tighten" }));
    const marker = await screen.findByTestId("marker");
    marker.focus();
    fireEvent.click(marker);
    const pop = await screen.findByTestId("marker-popover");
    await waitFor(() => expect(pop.contains(document.activeElement)).toBe(true));
    fireEvent.keyDown(document.activeElement!, { key: "Escape" });
    expect(screen.queryByTestId("marker-popover")).toBeNull();
    expect(document.activeElement).toBe(screen.getByTestId("marker"));
  });

  it("leaves the keys pressed elsewhere alone while it is open", async () => {
    await openEditor();
    await commands.markerAdd(1, JSON.stringify({ name: "Tighten" }));
    fireEvent.click(await screen.findByTestId("marker"));
    const pop = await screen.findByTestId("marker-popover");
    const outside = screen.getByTestId("history");
    outside.focus();
    fireEvent.keyDown(outside, { key: "Tab" });
    expect(pop.contains(document.activeElement)).toBe(false);
  });
});

describe("layout menu", () => {
  it("has a name and a tooltip of its own, for the narrow editor where only its icon shows", async () => {
    await openEditor();
    const button = screen.getByTestId("layout-menu-button");
    expect(button.getAttribute("aria-label")).toBe("Layout: Edit");
    expect(button.title).toBe("Layout: Edit");
  });
});

describe("timeline tools", () => {
  it("names the select and trim tools by what they do, not by their shortcut letter", async () => {
    await openEditor();
    const tools = screen.getByRole("group", { name: "Timeline tool" });
    expect(screen.getByTestId("tool-select").getAttribute("aria-label")).toBe("Select tool: move and trim (V)");
    expect(screen.getByTestId("tool-trim").getAttribute("aria-label")).toMatch(/^Trim tool: /);
    expect(tools.contains(screen.getByRole("button", { name: /^Select tool/ }))).toBe(true);
  });
});

describe("inspector fields", () => {
  async function inspect(kind: string) {
    render(<App />);
    fireEvent.click(screen.getByTestId("home-open"));
    await screen.findByTestId("editor");
    cleanup();
    const v = await commands.projectView();
    if (v.status !== "ok" || !v.data) throw new Error("no project");
    const item = { ...v.data.items[0], kind };
    const show = () => {
      render(<Inspector project={v.data!} item={item} onEdit={() => {}} onClose={() => {}} onCollapse={() => {}} />);
      return screen.getByTestId("inspector");
    };
    return { root: show(), show };
  }

  it("names a title's text box", async () => {
    const { root } = await inspect("text");
    await within(root).findByTestId("insp-text");
    expect(within(root).getByRole("textbox", { name: "Content" })).toBe(within(root).getByTestId("insp-text"));
  });

  it("names the in and out transition pickers", async () => {
    const { root } = await inspect("video");
    await within(root).findByTestId("insp-transitionIn");
    expect(within(root).getByRole("combobox", { name: "In" })).toBe(within(root).getByTestId("insp-transitionIn"));
    expect(within(root).getByRole("combobox", { name: "Out" })).toBe(within(root).getByTestId("insp-transitionOut"));
  });

  it("writes the alignment, italic and blend choices as words, and says which alignment is on", async () => {
    const { root } = await inspect("text");
    await within(root).findByTestId("insp-text");
    expect(["left", "center", "right"].map((a) => within(root).getByTestId(`insp-align-${a}`).textContent)).toEqual(["Left", "Center", "Right"]);
    expect(within(root).getByTestId("insp-align-center").getAttribute("aria-pressed")).toBe("true");
    expect(within(root).getByTestId("insp-align-left").getAttribute("aria-pressed")).toBe("false");
    expect(within(root).getByRole("button", { name: "Italic" }).getAttribute("aria-pressed")).toBe("false");
    fireEvent.click(within(root).getByRole("tab", { name: "General" }));
    const blend = await within(root).findByRole("combobox", { name: "Blend" });
    expect([...blend.querySelectorAll("option")].map((o) => o.textContent)).toEqual([
      "Normal",
      "Multiply",
      "Screen",
      "Overlay",
      "Darken",
      "Lighten",
      "Soft light",
      "Hard light",
      "Difference",
    ]);
  });

  it("names the start, end and text of each caption segment", async () => {
    const { root, show } = await inspect("caption");
    // The line is added to the project; the inspector shows it when it loads the clip again.
    fireEvent.click(await within(root).findByTestId("caption-add-segment"));
    await new Promise((r) => setTimeout(r, 50));
    cleanup();
    const segment = await within(show()).findByTestId("caption-segment");
    expect(within(segment).getByRole("textbox", { name: "Start" })).toBeTruthy();
    expect(within(segment).getByRole("textbox", { name: "End" })).toBeTruthy();
    expect(within(segment).getByRole("textbox", { name: "Text" })).toBeTruthy();
  });
});

describe("captions panel", () => {
  it("names each caption's text box by where the caption starts", async () => {
    await openEditor();
    fireEvent.click(screen.getByTestId("rail-captions"));
    fireEvent.click(await screen.findByTestId("caption-import"));
    await waitFor(() => expect(screen.getAllByTestId("caption-line").length).toBe(2));
    for (const line of screen.getAllByTestId("caption-line")) {
      const time = within(line).getByRole("button").textContent;
      expect(within(line).getByRole("textbox", { name: `Caption at ${time}` })).toBeTruthy();
    }
  });
});

describe("media panel", () => {
  it("puts a file's name in an element of its own, so a long name ends in an ellipsis instead of being cut", async () => {
    await openEditor();
    if (screen.queryByTestId("close-inspector")) fireEvent.click(screen.getByTestId("close-inspector"));
    const card = (await screen.findAllByTestId("media-card"))[0];
    const name = card.querySelector(".media-name-text");
    expect(name?.textContent).toBe(card.title.split(/[\\/]/).pop());
  });
});

describe("tooltips", () => {
  it("show the keyboard shortcut of the export, full screen, timeline and assistant buttons", async () => {
    await openEditor();
    expect(screen.getByTestId("open-export").title).toBe(`Export (${shortcutOf("export")})`);
    expect(screen.getByTestId("viewer-fullscreen").title).toBe(`Full screen (${shortcutOf("toggleFullscreen")}; Esc leaves)`);
    expect(screen.getByTestId("toggle-timeline").title).toBe(`Show timeline (${shortcutOf("toggleTimeline")})`);
    expect(screen.getByTestId("toggle-chat").title).toBe(`Show assistant (${shortcutOf("toggleChat")})`);
  });
});

describe("keys while a dialog is open", () => {
  async function exportOpenWithClipSelected() {
    await openEditor();
    fireEvent.pointerDown(screen.getAllByTestId("clip")[0], { button: 0, clientX: 300 });
    fireEvent.pointerUp(window);
    await screen.findByTestId("inspector");
    fireEvent.click(screen.getByTestId("open-export"));
    const dialog = await screen.findByTestId("export-dialog");
    return within(dialog).getByText("Advanced");
  }

  it("Escape closes the Export dialog from any control in it", async () => {
    const summary = await exportOpenWithClipSelected();
    summary.focus();
    fireEvent.keyDown(summary, { key: "Escape" });
    expect(screen.queryByTestId("export-dialog")).toBeNull();
  });

  it("Delete on a control in the Export dialog leaves the selected clip on the timeline", async () => {
    const summary = await exportOpenWithClipSelected();
    summary.focus();
    fireEvent.keyDown(summary, { key: "Delete" });
    await new Promise((r) => setTimeout(r, 100));
    expect(screen.getAllByTestId("clip").length).toBe(1);
  });

  it("Delete on a control in History leaves the selected clip on the timeline", async () => {
    await openEditor();
    fireEvent.pointerDown(screen.getAllByTestId("clip")[0], { button: 0, clientX: 300 });
    fireEvent.pointerUp(window);
    await screen.findByTestId("inspector");
    fireEvent.click(screen.getByTestId("history"));
    const close = within(await screen.findByRole("dialog", { name: "Project history" })).getAllByRole("button")[0];
    close.focus();
    fireEvent.keyDown(close, { key: "Delete" });
    await new Promise((r) => setTimeout(r, 100));
    expect(screen.getAllByTestId("clip").length).toBe(1);
  });
});

describe("marker lane", () => {
  it("calls an unnamed marker a marker, not only by its status", async () => {
    await openEditor();
    fireEvent.keyDown(window, { key: "m", code: "KeyM", altKey: true });
    const marker = await screen.findByTestId("marker");
    expect(marker.title).toBe("Marker · Open");
  });
});

describe("track headers", () => {
  it("names the mute button and says whether the track is muted and shown", async () => {
    await openEditor();
    const head = screen.getByTestId("track-Main");
    const mute = within(head).getByRole("button", { name: "Mute track" });
    expect(mute.getAttribute("aria-pressed")).toBe("false");
    expect(within(head).getByRole("button", { name: "Visibility" }).getAttribute("aria-pressed")).toBe("true");
  });
});
