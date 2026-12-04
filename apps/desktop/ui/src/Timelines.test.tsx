import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "./App";
import type { ProjectView_Serialize } from "./bindings";
import { commands } from "./bridge";
import { AngleGrid } from "./AngleGrid";
import { EDIT_ACTIONS, keyToAction } from "./keys";
import { INITIAL_TABS, closeTab, newTimelineName, openTab, programAt, pruneTabs, scopeProject } from "./timelines";

async function editor() {
  render(<App />);
  fireEvent.click(screen.getByTestId("home-open"));
  await screen.findByTestId("editor");
  await waitFor(() => expect(screen.getAllByTestId("clip").length).toBe(1));
}

async function rev(): Promise<number> {
  const v = await commands.projectView();
  if (v.status !== "ok" || !v.data) throw new Error("no project");
  return v.data.rev ?? 0;
}

const tab = (id: string) => screen.getAllByTestId(/timeline-tab/).find((t) => t.dataset.id === id)!;

describe("timeline tabs", () => {
  it("nesting shows the tab bar; opening a nest, switching and closing tabs create no revision", async () => {
    await editor();
    const clip = screen.getAllByTestId("clip")[0];
    const r0 = await rev();
    // Nest through the clip menu: one revision, the clip becomes a nest item.
    fireEvent.contextMenu(clip);
    fireEvent.click(await screen.findByText("Nest"));
    await waitFor(() => expect(screen.getByTestId("timeline-tabs")).toBeTruthy());
    expect(await rev()).toBe(r0 + 1);
    const nest = screen.getAllByTestId("clip").find((c) => c.dataset.nested)!;
    const nested = nest.dataset.nested!;
    const r1 = await rev();
    // Double-click opens the nested timeline in a tab: its own items show.
    fireEvent.doubleClick(nest);
    await waitFor(() => expect(tab(nested).getAttribute("aria-selected")).toBe("true"));
    expect(screen.getAllByTestId("clip").some((c) => c.dataset.nested)).toBe(false);
    // Back to the main tab, then close the nested tab.
    fireEvent.click(tab("tl_main"));
    await waitFor(() => expect(tab("tl_main").getAttribute("aria-selected")).toBe("true"));
    fireEvent.click(screen.getByLabelText(/^Close /));
    await waitFor(() => expect(screen.getAllByTestId("timeline-tab").length).toBe(1));
    expect(await rev()).toBe(r1);
  });
});

describe("new timeline from the tab bar", () => {
  it("a one-timeline project shows the tab bar; '+' adds Timeline 2 as one revision and opens its tab", async () => {
    await editor();
    const v0 = await commands.projectView();
    expect(v0.status === "ok" && v0.data?.timelines).toBeFalsy();
    expect(screen.getAllByTestId("timeline-tab").map((t) => t.dataset.id)).toEqual(["tl_main"]);
    const r0 = await rev();
    fireEvent.click(screen.getByTestId("timeline-new"));
    await waitFor(() => expect(screen.getAllByTestId("timeline-tab").length).toBe(2));
    expect(await rev()).toBe(r0 + 1);
    const v1 = await commands.projectView();
    const made = v1.status === "ok" ? v1.data?.timelines?.find((t) => t.id !== "tl_main") : undefined;
    expect(made?.name).toBe("Timeline 2");
    await waitFor(() => expect(tab(made!.id).getAttribute("aria-selected")).toBe("true"));
    // The new timeline is empty: Main's clip does not show in its tab.
    expect(screen.queryAllByTestId("clip").length).toBe(0);
    // A second "+" picks the next free name.
    fireEvent.click(screen.getByTestId("timeline-new"));
    await waitFor(() => expect(screen.getAllByTestId("timeline-tab").length).toBe(3));
    const v2 = await commands.projectView();
    expect(v2.status === "ok" ? v2.data?.timelines?.map((t) => t.name) : []).toEqual(["Main", "Timeline 2", "Timeline 3"]);
  });

  it("names skip ones in use", () => {
    expect(newTimelineName(null)).toBe("Timeline 2");
    const p = { timelines: [{ id: "tl_main", name: "Main" }, { id: "b", name: "Timeline 3" }] } as unknown as ProjectView_Serialize;
    expect(newTimelineName(p)).toBe("Timeline 4");
  });
});

describe("timeline view state", () => {
  const project = {
    rev: 1,
    tracks: [
      { id: "v", name: "V", kind: "video" },
      { id: "b1", name: "B1", kind: "video", timelineId: "tl_b" },
      { id: "a", name: "A", kind: "video", timelineId: "tl_cam", member: { role: "both", label: "Wide", angleNumber: 1 } },
      { id: "c", name: "C", kind: "video", timelineId: "tl_cam", member: { role: "angle", label: "Close", angleNumber: 2 } },
    ],
    items: [
      { id: "p", trackId: "v", kind: "multicam", start: 0, end: 10, nested: "tl_cam", angle: "a" },
      { id: "x", trackId: "b1", kind: "text", start: 0, end: 2 },
    ],
    media: [],
    timelines: [
      { id: "tl_main", name: "Main", kind: "edit", aspectRatio: "16:9", fps: 30, durationSeconds: 10 },
      { id: "tl_b", name: "B", kind: "edit", aspectRatio: "9:16", fps: 25, durationSeconds: 2 },
      { id: "tl_cam", name: "Cams", kind: "multicam", aspectRatio: "16:9", fps: 30, durationSeconds: 60 },
    ],
    aspectRatio: "16:9",
    fps: 30,
    durationSeconds: 10,
  } as unknown as ProjectView_Serialize;

  it("scopes tracks and items to a tab, keeps per-tab zoom, and prunes gone timelines", () => {
    const b = scopeProject(project, "tl_b")!;
    expect(b.tracks.map((t) => t.id)).toEqual(["b1"]);
    expect(b.items.map((i) => i.id)).toEqual(["x"]);
    expect([b.aspectRatio, b.fps]).toEqual(["9:16", 25]);
    expect(scopeProject(project, "tl_main")!.tracks.map((t) => t.id)).toEqual(["v"]);
    const s = openTab({ ...INITIAL_TABS, zoom: { tl_main: 40 } }, "tl_b");
    expect(s).toMatchObject({ open: ["tl_main", "tl_b"], active: "tl_b", zoom: { tl_main: 40 } });
    expect(closeTab(s, "tl_b").active).toBe("tl_main");
    expect(closeTab(s, "tl_main")).toBe(s);
    const gone = { ...project, timelines: project.timelines!.filter((t) => t.id !== "tl_b") };
    expect(pruneTabs(s, gone)).toMatchObject({ open: ["tl_main"], active: "tl_main" });
  });

  it("the angle grid switches on click and shows the live angle", async () => {
    expect(programAt(project, 3)?.id).toBe("p");
    expect(programAt(project, 12)).toBeNull();
    const picked: string[] = [];
    render(<AngleGrid project={project} playhead={3} onSwitch={(a) => picked.push(a)} />);
    const angles = screen.getAllByTestId("angle");
    expect(angles.map((a) => a.textContent)).toEqual(["1Wide", "2Close"]);
    expect(angles[0].getAttribute("aria-pressed")).toBe("true");
    fireEvent.click(angles[1]);
    expect(picked).toEqual(["c"]);
  });

  it("number keys 1–9 are angle switches", () => {
    const key = (k: string) => keyToAction({ key: k, shiftKey: false, metaKey: false, ctrlKey: false, altKey: false, target: null });
    expect(key("2")).toEqual({ type: "angle", n: 2 });
    expect(key("9")).toEqual({ type: "angle", n: 9 });
    expect(key("0")).toBeNull();
    expect(EDIT_ACTIONS.has("angle")).toBe(true);
  });
});
