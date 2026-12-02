import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { commands } from "./bridge";
import type { PeakRangeView } from "./bindings";
import { setSpeakerTint, speakerColorAt, type SpeakersView } from "./speakers";
import { drawWaveform } from "./waveform";

/** The editor with the Audio panel open; identify finds two speakers in the sample clip's media. */
async function audioPanel() {
  render(<App />);
  fireEvent.click(screen.getByTestId("home-open"));
  await screen.findByTestId("editor");
  await waitFor(() => expect(screen.getAllByTestId("clip").length).toBe(1));
  const view = await commands.projectView();
  if (view.status !== "ok" || !view.data) throw new Error("no project");
  const media = view.data.media[0].id;
  window.__oveMock!.speakers.found = {
    speakers: [
      { id: "S1", name: "S1", color: "#e5484d" },
      { id: "S2", name: "S2", color: "#3e63dd" },
    ],
    media: { [media]: [[0, 2, "S1"], [2, 4, "S2"], [4, 6, "S1"]] },
  };
  fireEvent.click(screen.getByTestId("rail-audio"));
  await screen.findByTestId("speakers");
  return media;
}

const rev = async () => {
  const v = await commands.projectView();
  return v.status === "ok" ? (v.data?.rev ?? 0) : 0;
};

describe("speakers section", () => {
  it("finds speakers as one revision and undo removes them", async () => {
    await audioPanel();
    const before = await rev();
    fireEvent.change(screen.getByTestId("speakers-threshold"), { target: { value: "0.6" } });
    fireEvent.click(screen.getByTestId("speakers-identify"));
    await screen.findByTestId("speaker-S1");
    expect(screen.getByTestId("speaker-S2")).toBeTruthy();
    expect((await rev()) - before).toBe(1);
    fireEvent.click(screen.getByTestId("undo"));
    await waitFor(() => expect(screen.queryByTestId("speaker-S1")).toBeNull());
  });

  it("renames, recolours, merges and splits, each as one revision", async () => {
    const media = await audioPanel();
    fireEvent.click(screen.getByTestId("speakers-identify"));
    await screen.findByTestId("speaker-S2");
    let r = await rev();

    const name = screen.getByTestId<HTMLInputElement>("speaker-name-S2");
    fireEvent.change(name, { target: { value: "Host" } });
    fireEvent.blur(name);
    await waitFor(() => expect(screen.getByTestId<HTMLInputElement>("speaker-name-S2").value).toBe("Host"));
    await waitFor(async () => expect(await rev()).toBe(r + 1));
    r += 1;
    // Unchanged on blur: no revision.
    fireEvent.blur(screen.getByTestId("speaker-name-S2"));

    fireEvent.change(screen.getByTestId("speaker-color-S1"), { target: { value: "#00ff00" } });
    await waitFor(() => expect(screen.getByTestId<HTMLInputElement>("speaker-color-S1").value).toBe("#00ff00"));
    await waitFor(async () => expect(await rev()).toBe(r + 1));
    r += 1;

    fireEvent.click(screen.getByTestId("speaker-split-S1"));
    fireEvent.click(await screen.findByTestId(`speaker-split-in-${media}`));
    await screen.findByTestId("speaker-S3");
    await waitFor(async () => expect(await rev()).toBe(r + 1));
    r += 1;

    fireEvent.click(screen.getByTestId("speaker-merge-S3"));
    fireEvent.click(await screen.findByTestId("speaker-merge-into-S1"));
    await waitFor(() => expect(screen.queryByTestId("speaker-S3")).toBeNull());
    await waitFor(async () => expect(await rev()).toBe(r + 1));

    // Each action undoes on its own: the merge first.
    fireEvent.click(screen.getByTestId("undo"));
    await screen.findByTestId("speaker-S3");
  });

  it("asks before downloading the model and shows its size", async () => {
    window.__oveMock!.speakers.modelInstalled = false;
    try {
      await audioPanel();
      const note = await screen.findByTestId("speakers-model");
      expect(note.textContent).toContain("29.6 MB");
      expect(screen.getByTestId<HTMLButtonElement>("speakers-identify").disabled).toBe(true);
      const install = vi.spyOn(commands, "installLocalModel");
      fireEvent.click(screen.getByTestId("speakers-download"));
      const dialog = await screen.findByTestId("speakers-confirm");
      expect(dialog.textContent).toContain("campplus-voxceleb");
      expect(dialog.textContent).toContain("Apache-2.0");
      expect(dialog.textContent).toContain("github.com");
      expect(install).not.toHaveBeenCalled();
      install.mockRestore();
    } finally {
      window.__oveMock!.speakers.modelInstalled = true;
    }
  });
});

describe("speaker tint", () => {
  const view: SpeakersView = {
    rev: 1,
    speakers: [
      { id: "S1", name: "Host", color: "#e5484d" },
      { id: "S2", name: "Guest", color: "#3e63dd" },
    ],
    media: { m: { identified: true, ranges: [[0, 2, "S1"], [2, 4, "S2"]] } },
    model: { id: "campplus-voxceleb", installed: true, runtimeInstalled: true, downloadBytes: 1, host: "", licence: "" },
  };

  it("finds the speaker at a source time, and none when tint is off", () => {
    expect(speakerColorAt(view, "m", 1)).toBe("#e5484d");
    expect(speakerColorAt(view, "m", 3)).toBe("#3e63dd");
    expect(speakerColorAt(view, "m", 5)).toBeNull();
    expect(speakerColorAt(view, "other", 1)).toBeNull();
    setSpeakerTint(false);
    expect(speakerColorAt(view, "m", 1)).toBeNull();
    setSpeakerTint(true);
  });

  it("draws each column in its speaker's colour, and a recolour changes it", () => {
    const peaks = { status: "ready", bins: 4, channels: 1, data: [-100, 100, -100, 100, -100, 100, -100, 100] } as unknown as PeakRangeView;
    const fills: string[] = [];
    const ctx = {
      clearRect: () => undefined,
      fillRect: function (this: { fillStyle: string }) {
        fills.push(this.fillStyle);
      },
      fillStyle: "",
    } as unknown as CanvasRenderingContext2D;
    const colorOf = (v: SpeakersView) => (x: number) => speakerColorAt(v, "m", x);
    drawWaveform(ctx, peaks, false, 4, 20, () => 1, "grey", colorOf(view));
    expect(fills).toEqual(["#e5484d", "#e5484d", "#3e63dd", "#3e63dd"]);
    fills.length = 0;
    const recoloured = { ...view, speakers: [{ ...view.speakers[0], color: "#00ff00" }, view.speakers[1]] };
    drawWaveform(ctx, peaks, false, 4, 20, () => 1, "grey", colorOf(recoloured));
    expect(fills).toEqual(["#00ff00", "#00ff00", "#3e63dd", "#3e63dd"]);
  });
});

void act;
