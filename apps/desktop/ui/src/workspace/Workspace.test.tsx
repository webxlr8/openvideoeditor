// Layout presets, splitters, maximise and the Vertical suggestion (add-workspace-modes-and-background-access tasks
// 1.1 and 1.3), in the editor against the browser mock.

import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "../App";
import { commands } from "../bridge";
import { getPreferences, initPreferences } from "../prefs/store";
import { cssSizes, dragSize, maximisedLayout, shouldSuggestVertical, sizesFor, toggleMaximise, withSize } from "./layout";

async function openEditor() {
  render(<App />);
  await act(() => initPreferences());
  fireEvent.click(screen.getByTestId("home-blank"));
  await screen.findByTestId("project-bar");
  return screen.findByTestId("editor");
}

const chooseLayout = (id: string) => {
  fireEvent.click(screen.getByTestId("layout-menu-button"));
  fireEvent.click(screen.getByTestId(`layout-menu-item-${id}`));
};

/** Drags a splitter by `dx`/`dy` CSS pixels. */
function drag(testId: string, dx: number, dy = 0) {
  const s = screen.getByTestId(testId);
  fireEvent.pointerDown(s, { button: 0, clientX: 500, clientY: 500, pointerId: 1 });
  fireEvent.pointerMove(s, { clientX: 500 + dx, clientY: 500 + dy, pointerId: 1 });
  fireEvent.pointerUp(s, { clientX: 500 + dx, clientY: 500 + dy, pointerId: 1 });
}

describe("layout presets and splitters (1.1)", () => {
  it("keeps each preset's sizes: widen the chat in Assistant, go to Edit and back", async () => {
    const editor = await openEditor();
    if (!screen.queryByTestId("chat")) fireEvent.click(screen.getByTestId("toggle-chat"));
    chooseLayout("assistant");
    await waitFor(() => expect(editor.getAttribute("data-preset")).toBe("assistant"));
    const before = sizesFor("assistant", getPreferences().layout.sizes).chat;
    // The chat is on the right: dragging its splitter left widens it.
    drag("splitter-chat", -window.innerWidth * 0.1);
    const widened = getPreferences().layout.sizes.assistant?.chat ?? 0;
    expect(widened).toBe(before + 100);
    expect(editor.style.getPropertyValue("--chat-w")).toContain(`${widened / 10}vw`);

    chooseLayout("edit");
    await waitFor(() => expect(editor.getAttribute("data-preset")).toBe("edit"));
    expect(editor.style.getPropertyValue("--chat-w")).toContain(`${sizesFor("edit", {}).chat / 10}vw`);

    chooseLayout("assistant");
    await waitFor(() => expect(editor.style.getPropertyValue("--chat-w")).toContain(`${widened / 10}vw`));
    // Stored in the preferences file, not in web storage.
    const stored = await commands.preferencesGet();
    expect(stored.status === "ok" && stored.data.preferences.layout.sizes.assistant?.chat).toBe(widened);
  });

  it("maximises the focused timeline with the key and restores it on the second press", async () => {
    const editor = await openEditor();
    const timeline = screen.getByTestId("timeline");
    const height = editor.style.getPropertyValue("--timeline-h");
    fireEvent.pointerDown(timeline);
    fireEvent.keyDown(window, { key: "`", code: "Backquote" });
    await waitFor(() => expect(editor.getAttribute("data-maximised")).toBe("timeline"));
    expect(screen.queryByTestId("viewer-area")).toBeNull();
    expect(screen.queryByTestId("chat")).toBeNull();
    expect(screen.getByTestId("timeline")).toBeTruthy();

    fireEvent.keyDown(window, { key: "`", code: "Backquote" });
    await waitFor(() => expect(editor.getAttribute("data-maximised")).toBe(""));
    expect(screen.getByTestId("viewer-area")).toBeTruthy();
    expect(editor.style.getPropertyValue("--timeline-h")).toBe(height);
  });

  it("switches presets from their keys and shows the preset's panels", async () => {
    const editor = await openEditor();
    fireEvent.keyDown(window, { key: "3", ctrlKey: true });
    await waitFor(() => expect(editor.getAttribute("data-preset")).toBe("review"));
    // Review: the viewer large, no side panel, no chat.
    expect(screen.queryByTestId("side-panel")).toBeNull();
    expect(screen.queryByTestId("chat")).toBeNull();
    fireEvent.keyDown(window, { key: "1", ctrlKey: true });
    await waitFor(() => expect(editor.getAttribute("data-preset")).toBe("edit"));
  });
});

describe("region sizes on small windows", () => {
  it("keeps the side panel and chat at their old widths from 1280 px up and shrinks them below", () => {
    const css = cssSizes({ panel: 200, chat: 250, timeline: 300 });
    // 25vw and 30vw are exactly 320 px and 384 px on a 1280 px window; on 1024 px they leave the viewer room.
    expect(css["--panel-w"]).toBe("max(min(320px, 25vw), 20vw)");
    expect(css["--chat-w"]).toBe("max(min(384px, 30vw), 25vw)");
    expect(css["--timeline-h"]).toBe("max(120px, 30vh)");
  });
});

describe("full-screen viewer (2.1)", () => {
  it("enters with the Toggle Fullscreen chord and Esc returns at the same playhead", async () => {
    render(<App />);
    fireEvent.click(screen.getByTestId("home-open"));
    await screen.findByTestId("editor");
    for (let i = 0; i < 12; i++) fireEvent.keyDown(window, { key: "ArrowRight" });
    await waitFor(() => expect(screen.getByTestId("timecode").textContent).toBe("00:00:00:12"));
    const before = screen.getByTestId("timecode").textContent;
    fireEvent.keyDown(window, { key: "f", code: "KeyF" });
    await waitFor(() => expect(screen.getByTestId("viewer-area").getAttribute("data-full")).toBe("true"));
    const controls = screen.getByTestId("fullscreen-controls");
    expect(controls).toBeTruthy();
    expect(screen.getByTestId("fs-timecode").textContent).toBe(before);
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(screen.getByTestId("viewer-area").getAttribute("data-full")).toBe("false"));
    expect(screen.getByTestId("timecode").textContent).toBe(before);
    expect(screen.getByTestId("editor").getAttribute("data-preset")).toBe("edit");
  });
});

describe("agent access from the editor (3.3)", () => {
  it("pauses and resumes agent access", async () => {
    await openEditor();
    const button = () => screen.getByTestId("agent-access");
    await waitFor(() => expect(button().getAttribute("data-paused")).toBe("false"));
    fireEvent.click(button());
    await waitFor(() => expect(button().getAttribute("data-paused")).toBe("true"));
    expect(window.__oveMock!.agentPaused).toBe(true);
    expect(button().textContent).toContain("Agents paused");
    fireEvent.click(button());
    await waitFor(() => expect(button().getAttribute("data-paused")).toBe("false"));
    expect(window.__oveMock!.agentPaused).toBe(false);
  });
});

describe("layout math", () => {
  it("clamps drags and keeps other presets' sizes", () => {
    expect(dragSize("chat", 300, -2000, 1000, -1)).toBe(550);
    expect(dragSize("panel", 150, -2000, 1000, 1)).toBe(100);
    const s = withSize({ review: { panel: 120, chat: 200, timeline: 300 } }, "edit", "timeline", 400);
    expect(s.review).toEqual({ panel: 120, chat: 200, timeline: 300 });
    expect(s.edit.timeline).toBe(400);
    expect(toggleMaximise(null, "chat")).toBe("chat");
    expect(toggleMaximise("chat", "chat")).toBeNull();
    expect(toggleMaximise("chat", "viewer")).toBe("viewer");
    const l = { panelOpen: true, chatOpen: true, timelineOpen: true, viewerOpen: true };
    expect(maximisedLayout(l, null)).toBe(l);
    expect(maximisedLayout(l, "viewer")).toEqual({ panelOpen: false, chatOpen: false, timelineOpen: false, viewerOpen: true });
  });
});

describe("Vertical suggestion (1.3)", () => {
  it("is due once for a portrait project only", () => {
    expect(shouldSuggestVertical("9:16", "p", "edit", [])).toBe(true);
    expect(shouldSuggestVertical("4:5", "p", "edit", [])).toBe(true);
    expect(shouldSuggestVertical("16:9", "p", "edit", [])).toBe(false);
    expect(shouldSuggestVertical("1:1", "p", "edit", [])).toBe(false);
    expect(shouldSuggestVertical("9:16", "p", "vertical", [])).toBe(false);
    expect(shouldSuggestVertical("9:16", "p", "edit", ["p"])).toBe(false);
  });

  async function makeVertical() {
    const editor = await openEditor();
    fireEvent.click(screen.getByTestId("aspect-button"));
    fireEvent.click(screen.getByTestId("aspect-item-9:16"));
    await screen.findByTestId("vertical-suggest");
    return editor;
  }

  it("accepting switches to Vertical", async () => {
    const editor = await makeVertical();
    fireEvent.click(screen.getByTestId("vertical-accept"));
    await waitFor(() => expect(editor.getAttribute("data-preset")).toBe("vertical"));
    expect(screen.queryByTestId("vertical-suggest")).toBeNull();
  });

  it("declining keeps the layout and never asks again for that project", async () => {
    const editor = await makeVertical();
    fireEvent.click(screen.getByTestId("vertical-decline"));
    expect(screen.queryByTestId("vertical-suggest")).toBeNull();
    expect(editor.getAttribute("data-preset")).toBe("edit");
    expect(getPreferences().verticalSuggested).toHaveLength(1);
    // Back to 16:9 and to 9:16 again: no second suggestion.
    fireEvent.click(screen.getByTestId("aspect-button"));
    fireEvent.click(screen.getByTestId("aspect-item-16:9"));
    fireEvent.click(screen.getByTestId("aspect-button"));
    fireEvent.click(screen.getByTestId("aspect-item-9:16"));
    await waitFor(() => expect(screen.getByTestId("aspect-button").textContent).toContain("9:16"));
    expect(screen.queryByTestId("vertical-suggest")).toBeNull();
  });
});
