import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "./App";
import { commands } from "./bridge";

const clips = () => screen.queryAllByTestId("clip");

async function editorWithCameraAndRecorder() {
  render(<App />);
  fireEvent.click(screen.getByTestId("home-open"));
  await screen.findByTestId("editor");
  await waitFor(() => expect(clips().length).toBe(1));
  await act(async () => window.__oveMock!.routePaths(["/tmp/Recorder.wav"]));
  await waitFor(() => expect(clips().length).toBe(2));
}

describe("audio sync", () => {
  it("synchronises the selection against the clicked clip and shows a summary", async () => {
    await editorWithCameraAndRecorder();
    const camera = clips().find((c) => c.textContent?.includes("Sample clip.mov"))!;
    const recorder = clips().find((c) => c.textContent?.includes("Recorder.wav"))!;
    const before = recorder.getAttribute("title");
    fireEvent.pointerDown(camera, { button: 0, clientX: 300 });
    fireEvent.pointerUp(window);
    fireEvent.pointerDown(recorder, { button: 0, clientX: 300, ctrlKey: true });
    fireEvent.pointerUp(window);
    fireEvent.contextMenu(camera, { clientX: 300, clientY: 600 });
    fireEvent.click(await screen.findByTestId("menu-sync"));
    const summary = await screen.findByTestId("sync-summary");
    expect(summary.textContent).toContain("Synchronised 1 of 1 item");
    await waitFor(() =>
      expect(clips().find((c) => c.textContent?.includes("Recorder.wav"))!.getAttribute("title")).not.toBe(before),
    );
    expect(clips().find((c) => c.textContent?.includes("Recorder.wav"))!.getAttribute("title")).toContain("00:01.50");
    // One revision: one undo puts the recorder back.
    fireEvent.click(screen.getByTestId("undo"));
    await waitFor(() =>
      expect(clips().find((c) => c.textContent?.includes("Recorder.wav"))!.getAttribute("title")).toBe(before),
    );
    fireEvent.click(screen.getByTestId("sync-summary-close"));
    expect(screen.queryByTestId("sync-summary")).toBeNull();
  });

  it("offers no sync for a single clip", async () => {
    await editorWithCameraAndRecorder();
    const camera = clips().find((c) => c.textContent?.includes("Sample clip.mov"))!;
    fireEvent.pointerDown(camera, { button: 0, clientX: 300 });
    fireEvent.pointerUp(window);
    fireEvent.contextMenu(camera, { clientX: 300, clientY: 600 });
    await screen.findByTestId("menu-delete");
    expect(screen.queryByTestId("menu-sync")).toBeNull();
  });
});

describe("snap to beats", () => {
  // The clip title ends with its end time as mm:ss.cc.
  const endOf = (c: HTMLElement) => {
    const m = /–(\d+):(\d+)\.(\d+)$/.exec(c.getAttribute("title") ?? "")!;
    return Number(m[1]) * 60 + Number(m[2]) + Number(m[3]) / 100;
  };

  async function editorWithMusic() {
    render(<App />);
    fireEvent.click(screen.getByTestId("home-open"));
    await screen.findByTestId("editor");
    await waitFor(() => expect(clips().length).toBe(1));
    await act(async () => window.__oveMock!.routePaths(["/tmp/Music.wav"]));
    await waitFor(() => expect(clips().length).toBe(2));
  }

  /** Drags the camera clip's end edge (at 60 s) to timeline second `to`. */
  async function dragCameraEnd(to: number) {
    const camera = clips().find((c) => c.textContent?.includes("Sample clip.mov"))!;
    const pps = parseFloat(camera.style.width) / 60;
    const dx = (to - 60) * pps;
    fireEvent.pointerDown(camera, { button: 0, clientX: 300 });
    fireEvent.pointerUp(window);
    const handle = await screen.findByTestId("trim-end");
    const before = endOf(camera);
    fireEvent.pointerDown(handle, { button: 0, clientX: 500 });
    await act(async () => {
      window.dispatchEvent(new MouseEvent("pointermove", { clientX: 500 + dx }));
      window.dispatchEvent(new MouseEvent("pointerup", { clientX: 500 + dx }));
    });
    await waitFor(() => expect(endOf(clips().find((c) => c.textContent?.includes("Sample clip.mov"))!)).not.toBe(before));
    return endOf(clips().find((c) => c.textContent?.includes("Sample clip.mov"))!);
  }

  it("draws beat marks and lands a dragged edge on a downbeat", async () => {
    await editorWithMusic();
    expect(screen.queryAllByTestId("beat-mark").length).toBe(0);
    fireEvent.click(screen.getByTestId("snap-beats"));
    await waitFor(() => expect(screen.queryAllByTestId("downbeat-mark").length).toBeGreaterThan(0));
    expect(screen.queryAllByTestId("beat-mark").length).toBeGreaterThan(0);
    const end = await dragCameraEnd(56.35);
    // 56.35 s: the beat at 56.5 s is closer, but the downbeat at 56 s is in reach and wins.
    expect(end).toBe(56);
  });

  it("draws no marks and does not snap to beats when the option is off", async () => {
    await editorWithMusic();
    expect(screen.queryAllByTestId("beat-mark").length).toBe(0);
    const end = await dragCameraEnd(56.35);
    expect(end).not.toBe(56);
    expect(end).not.toBe(56.5);
    expect(screen.queryAllByTestId("downbeat-mark").length).toBe(0);
  });
});

describe("denoise", () => {
  const mock = () => window.__oveMock!;
  const task = (progress: number) => ({
    tasks: [{ id: 1, kind: "denoise", label: "Denoise: Sample clip.mov", project: "/lib/Demo.ove", priority: "analysis",
      state: "running", pauseReason: null, progress, runningAlone: false }],
    paused: [],
    runAnyway: [],
  });
  async function inspectorAudio() {
    render(<App />);
    fireEvent.click(screen.getByTestId("home-open"));
    await screen.findByTestId("editor");
    await waitFor(() => expect(clips().length).toBe(1));
    const clip = clips()[0];
    fireEvent.pointerDown(clip, { button: 0, clientX: 300 });
    fireEvent.pointerUp(window);
    await screen.findByTestId("inspector");
    fireEvent.click(screen.getByTestId("insp-tab-audio"));
    return screen.findByTestId<HTMLInputElement>("insp-denoise");
  }
  async function amount(): Promise<unknown> {
    const v = await commands.projectView();
    const id = v.status === "ok" && v.data ? v.data.items[0].id : "";
    const d = await commands.itemDetail(id);
    return d.status === "ok" ? (JSON.parse(d.data) as Record<string, unknown>).denoise : undefined;
  }

  it("sets the amount as one revision, shows progress until the cleaned sound is ready, and undoes", async () => {
    mock().denoise = { state: "cleaning", progress: 0.4, error: null };
    const slider = await inspectorAudio();
    expect(screen.queryByTestId("denoise-chip")).toBeNull();
    fireEvent.change(slider, { target: { value: "70" } });
    fireEvent.pointerUp(slider);
    await waitFor(async () => expect(await amount()).toBe(70));
    const chip = await screen.findByTestId("denoise-chip");
    expect(chip.textContent).toContain("Cleaning sound 40%: original sound until ready");
    // A background task update asks again: now it is ready.
    mock().denoise = { state: "ready", progress: null, error: null };
    act(() => mock().setTasks(task(1)));
    await waitFor(() => expect(screen.getByTestId("denoise-chip").textContent).toBe("Cleaned sound ready"));
    fireEvent.click(screen.getByTestId("undo"));
    await waitFor(async () => expect(await amount()).toBeUndefined());
    await waitFor(() => expect(screen.queryByTestId("denoise-chip")).toBeNull());
  });

  it("says when cleaning failed and tries again", async () => {
    mock().denoise = { state: "failed", progress: null, error: "the model could not be loaded" };
    const slider = await inspectorAudio();
    fireEvent.change(slider, { target: { value: "50" } });
    fireEvent.pointerUp(slider);
    const chip = await screen.findByTestId("denoise-chip");
    await waitFor(() => expect(chip.textContent).toContain("Could not clean the sound: the model could not be loaded"));
    fireEvent.click(screen.getByTestId("denoise-retry"));
    await waitFor(() => expect(screen.getByTestId("denoise-chip").textContent).toContain("Waiting to clean the sound"));
    // Off clears the amount.
    fireEvent.change(screen.getByTestId("insp-denoise"), { target: { value: "0" } });
    fireEvent.pointerUp(screen.getByTestId("insp-denoise"));
    await waitFor(async () => expect(await amount()).toBeUndefined());
  });
});
