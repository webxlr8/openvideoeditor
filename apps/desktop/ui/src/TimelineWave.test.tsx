// Timeline and transport fixes from the pre-alpha UI pass: each test is one thing a person saw go wrong.
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { commands } from "./bridge";
import { addItems } from "./edit";

// Each test opens the whole app; on a busy machine that alone can take longer than the default 5 s.
vi.setConfig({ testTimeout: 60_000 });

async function view() {
  const v = await commands.projectView();
  if (v.status !== "ok" || !v.data) throw new Error("no project");
  return v.data;
}

async function openEditor() {
  render(<App />);
  fireEvent.click(screen.getByTestId("home-open"));
  await screen.findByTestId("editor");
  await waitFor(() => expect(screen.getAllByTestId("clip").length).toBeGreaterThan(0));
}

describe("agent outlines", () => {
  it("sit on their clip below a track whose keyframe lanes are open", async () => {
    await openEditor();
    const main = screen.getAllByTestId("clip")[0];
    // A title on the Text track (above Main) with two keyframed properties: two lanes when expanded.
    await act(async () => {
      await addItems([{ trackId: "t_text", type: "text", startTime: 0, endTime: 3, name: "Title", textContent: "Hi" }]);
    });
    const title = (await view()).items.find((i) => i.trackId === "t_text")!;
    await act(async () => {
      await commands.keyframesSet(title.id, "opacity", JSON.stringify([{ time: 0, value: 0 }, { time: 1, value: 1 }]), null);
      await commands.keyframesSet(title.id, "scale", JSON.stringify([{ time: 0, value: 1 }, { time: 1, value: 2 }]), null);
    });
    fireEvent.click(await screen.findByTestId("kf-toggle-Text"));
    await screen.findByTestId("kf-lanes");
    const rows = [...document.querySelectorAll(".tracks > .track")];
    const row = rows.findIndex((r) => r.contains(main));
    act(() => window.__oveMock!.activity({ actor: "mcp:s1", name: "Claude Code", kind: "change", ids: [main.dataset.id!] }));
    const outline = await screen.findByTestId("activity-outline", {}, { timeout: 5000 });
    // Ruler 30 px, marker lane 22 px, track rows 41 px, two keyframe lanes of 24 px above, outline inset by 2 px.
    expect(parseFloat(outline.style.top)).toBe(30 + 22 + row * 41 + 2 * 24 + 2);
  });
});

describe("clips from the keyboard", () => {
  /** The editor's clip on Main, a second clip after it on Main and a title above on Text. */
  async function threeClips() {
    await openEditor();
    const first = (await view()).items[0];
    await act(async () => {
      await addItems([
        { trackId: first.trackId, type: "text", startTime: (first.end ?? 0) + 1, endTime: (first.end ?? 0) + 3, name: "Second", textContent: "Second" },
        { trackId: "t_text", type: "text", startTime: 0, endTime: 2, name: "Above", textContent: "Above" },
      ]);
    });
    await waitFor(() => expect(screen.getAllByTestId("clip")).toHaveLength(3));
    const clip = (name: string) => screen.getAllByTestId("clip").find((c) => c.getAttribute("aria-label")?.startsWith(name))!;
    return { first: clip(first.name), second: clip("Second"), above: clip("Above") };
  }
  const transportCalls = () => window.__oveMock!.calls.filter((c) => c.startsWith("transport:step")).length;

  it("are one tab stop, named, in a list per track", async () => {
    const { first, second, above } = await threeClips();
    // With nothing selected the first clip in track order (Text comes before Main) takes the tab stop; the others wait
    // for the arrows. A selected clip takes it instead.
    fireEvent.keyDown(document.body, { key: "Escape" });
    await waitFor(() => expect([above, first, second].map((c) => c.tabIndex)).toEqual([0, -1, -1]));
    fireEvent.pointerDown(second, { button: 0, clientX: 0, clientY: 0 });
    fireEvent.pointerUp(window, { clientX: 0, clientY: 0 });
    await waitFor(() => expect([above, first, second].map((c) => c.tabIndex)).toEqual([-1, -1, 0]));
    expect(above.getAttribute("role")).toBe("option");
    expect(above.getAttribute("aria-label")).toMatch(/^Above, 00:00\.00 to 00:02\.00$/);
    expect(screen.getByRole("listbox", { name: "Main" }).contains(first)).toBe(true);
  });

  it("move along a track and between tracks with the arrows, selecting as they go, instead of stepping frames", async () => {
    const { first, second, above } = await threeClips();
    const steps = transportCalls();
    first.focus();
    fireEvent.keyDown(first, { key: "ArrowRight" });
    expect(document.activeElement).toBe(second);
    await waitFor(() => expect(second.getAttribute("aria-selected")).toBe("true"));
    expect(second.tabIndex).toBe(0);
    fireEvent.keyDown(second, { key: "ArrowLeft" });
    expect(document.activeElement).toBe(first);
    // Captions and Overlay hold no clips: up goes on to Text.
    fireEvent.keyDown(first, { key: "ArrowUp" });
    expect(document.activeElement).toBe(above);
    await waitFor(() => expect(above.getAttribute("aria-selected")).toBe("true"));
    fireEvent.keyDown(above, { key: "ArrowDown" });
    expect(document.activeElement).toBe(first);
    expect(transportCalls()).toBe(steps);
  });

  it("keep the arrows stepping frames after a mouse click on a clip", async () => {
    const { first } = await threeClips();
    // A press does not give the clip the keyboard focus (the default of mousedown is prevented).
    expect(fireEvent.mouseDown(first)).toBe(false);
    expect(document.activeElement).not.toBe(first);
  });

  it("hand the focus to the next clip on the track when the focused one is deleted", async () => {
    const { first, second } = await threeClips();
    first.focus();
    fireEvent.keyDown(first, { key: "ArrowRight" });
    fireEvent.keyDown(second, { key: "ArrowLeft" });
    await waitFor(() => expect(first.getAttribute("aria-selected")).toBe("true"));
    fireEvent.keyDown(first, { key: "Delete" });
    await waitFor(() => expect(screen.getAllByTestId("clip")).toHaveLength(2));
    await waitFor(() => expect(document.activeElement?.getAttribute("aria-label")).toMatch(/^Second/));
  });

  it("open their menu with the menu key, take the arrows in it and give the focus back on Escape", async () => {
    const { second } = await threeClips();
    second.focus();
    fireEvent.keyDown(second, { key: "F10", shiftKey: true });
    const menu = await screen.findByTestId("clip-menu");
    const items = [...menu.querySelectorAll<HTMLButtonElement>("[role=menuitem]:not(:disabled)")];
    expect(document.activeElement).toBe(items[0]);
    fireEvent.keyDown(items[0], { key: "ArrowDown" });
    expect(document.activeElement).toBe(items[1]);
    fireEvent.keyDown(items[1], { key: "Escape" });
    await waitFor(() => expect(screen.queryByTestId("clip-menu")).toBeNull());
    expect(document.activeElement).toBe(second);
  });
});

describe("ruler and timeline controls", () => {
  it("labels quarter-second ticks with their real time when zoomed in", async () => {
    await openEditor();
    for (let n = 0; n < 20; n++) fireEvent.keyDown(document.body, { key: "=" });
    const ruler = screen.getByTestId("ruler");
    await waitFor(() => expect(ruler.textContent).toContain("0.25s"));
    expect(ruler.textContent).not.toContain("0.3s");
  });

  it("names the snap-to-beats button", async () => {
    await openEditor();
    expect(screen.getByRole("button", { name: "Snap to beats" })).toBe(screen.getByTestId("snap-beats"));
  });
});

describe("dragging with snapping on", () => {
  /** The editor's clip A on Main, and clip B two seconds after it; the scale in pixels per second. */
  async function twoClips() {
    await openEditor();
    const a = (await view()).items[0];
    await act(async () => {
      await addItems([{ trackId: a.trackId, type: "text", startTime: (a.end ?? 0) + 2, endTime: (a.end ?? 0) + 4, name: "B", textContent: "B" }]);
    });
    await waitFor(() => expect(screen.getAllByTestId("clip")).toHaveLength(2));
    const [elA, elB] = [a.id, (await view()).items.find((i) => i.name === "B")!.id].map(
      (id) => screen.getAllByTestId("clip").find((c) => c.dataset.id === id)!,
    );
    const pps = parseFloat(elB.style.left) / ((a.end ?? 0) + 2);
    return { a, elA, elB, pps };
  }

  it("lands a moved clip on the edge its start comes near, though its end has nothing near", async () => {
    const { a, elB, pps } = await twoClips();
    const dx = -2 * pps + 3;
    fireEvent.pointerDown(elB, { button: 0, clientX: 0, clientY: 0 });
    fireEvent.pointerMove(window, { clientX: dx, clientY: 0 });
    fireEvent.pointerUp(window, { clientX: dx, clientY: 0 });
    await waitFor(async () => expect((await view()).items.find((i) => i.name === "B")!.start).toBeCloseTo(a.end ?? 0, 3));
  });

  it("shows a moved clip where it will land: snapped to the edge it comes near", async () => {
    const { a, elB, pps } = await twoClips();
    // B's start dragged to 3 px after A's end: within reach of the snap, so it lands on A's end.
    const dx = -2 * pps + 3;
    fireEvent.pointerDown(elB, { button: 0, clientX: 0, clientY: 0 });
    fireEvent.pointerMove(window, { clientX: dx, clientY: 0 });
    await waitFor(() => expect(elB.classList.contains("dragging")).toBe(true));
    expect(parseFloat(elB.style.left)).toBeCloseTo((a.end ?? 0) * pps, 3);
    fireEvent.pointerUp(window, { clientX: dx, clientY: 0 });
    await waitFor(async () => expect((await view()).items.find((i) => i.name === "B")!.start).toBeCloseTo(a.end ?? 0, 3));
  });

  it("shows a trimmed edge where it will land: snapped to the edge it comes near", async () => {
    const { a, elA, pps } = await twoClips();
    fireEvent.pointerDown(elA, { button: 0, clientX: 0, clientY: 0 });
    fireEvent.pointerUp(window, { clientX: 0, clientY: 0 });
    const handle = await waitFor(() => elA.querySelector<HTMLElement>("[data-testid=trim-end]")!);
    // A's end dragged to 3 px before B's start (two seconds later): it snaps onto B's start.
    const dx = 2 * pps - 3;
    fireEvent.pointerDown(handle, { button: 0, clientX: 0, clientY: 0 });
    fireEvent.pointerMove(window, { clientX: dx, clientY: 0 });
    await waitFor(() => expect(parseFloat(elA.style.width)).toBeCloseTo(((a.end ?? 0) + 2 - (a.start ?? 0)) * pps, 3));
    fireEvent.pointerUp(window, { clientX: dx, clientY: 0 });
  });
});
