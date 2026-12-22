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
