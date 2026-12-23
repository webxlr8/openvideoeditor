// The Audio panel's speakers and Duck popover and the Inspector's denoise chip, found in the UI pass before the alpha.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { act, configure, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { App } from "./App";
import { commands } from "./bridge";
import { DenoiseChip } from "./DenoiseSection";

// The app takes its time to answer on a busy machine.
configure({ asyncUtilTimeout: 10_000 });

const mock = () => window.__oveMock!;

async function audioPanel() {
  render(<App />);
  fireEvent.click(screen.getByTestId("home-open"));
  await screen.findByTestId("editor");
  await waitFor(() => expect(screen.getAllByTestId("clip").length).toBe(1));
  const view = await commands.projectView();
  if (view.status !== "ok" || !view.data) throw new Error("no project");
  const p = view.data;
  const clip = p.items[0];
  const audio = p.tracks.find((t) => t.kind === "audio")!;
  await act(async () => {
    await commands.addItems(JSON.stringify([{ trackId: audio.id, type: "audio", startTime: 0, endTime: clip.end, mediaItemId: clip.mediaId, name: "Score" }]), null);
  });
  await waitFor(() => expect(screen.getAllByTestId("clip").length).toBe(2));
  fireEvent.click(screen.getByTestId("rail-audio"));
  await screen.findByTestId("speakers");
  return { main: clip.trackId };
}

afterEach(() => {
  mock().speakers.modelInstalled = true;
  mock().denoise = { state: "ready", progress: null, error: null };
});

describe("finding speakers", () => {
  it("shows a failure once", async () => {
    mock().speakers.modelInstalled = true;
    await audioPanel();
    const find = await screen.findByTestId<HTMLButtonElement>("speakers-identify");
    await waitFor(() => expect(find.disabled).toBe(false));
    // The model goes missing after the panel showed it installed.
    mock().speakers.modelInstalled = false;
    fireEvent.click(find);
    await screen.findAllByText("The speaker model is not installed.");
    await new Promise((r) => setTimeout(r, 50));
    expect(screen.getAllByText("The speaker model is not installed.")).toHaveLength(1);
  });
});

describe("the Duck popover", () => {
  it("drops its preview when a setting changes, since it no longer says what Duck would do", async () => {
    const { main } = await audioPanel();
    fireEvent.click(screen.getByTestId("audio-duck-open"));
    fireEvent.change(await screen.findByTestId("duck-under"), { target: { value: main } });
    fireEvent.click(screen.getByTestId("duck-preview-run"));
    await screen.findByTestId("duck-preview");
    fireEvent.change(screen.getByTestId("duck-depth"), { target: { value: "-20" } });
    expect(screen.queryByTestId("duck-preview")).toBeNull();
  });

  it("says whether it is open, and Escape closes it and gives the focus back to its button", async () => {
    await audioPanel();
    const open = screen.getByTestId("audio-duck-open");
    expect(open.getAttribute("aria-expanded")).toBe("false");
    open.focus();
    fireEvent.click(open);
    expect(open.getAttribute("aria-expanded")).toBe("true");
    const depth = await screen.findByTestId("duck-depth");
    depth.focus();
    fireEvent.keyDown(depth, { key: "Escape" });
    expect(screen.queryByTestId("duck-popover")).toBeNull();
    expect(document.activeElement).toBe(open);
    expect(open.getAttribute("aria-expanded")).toBe("false");
  });
});

describe("the denoise chip after a failed clean-up", () => {
  it("wraps the reason so it can be read, and keeps Try again in view", async () => {
    const style = document.createElement("style");
    style.textContent = readFileSync(join(__dirname, "styles.css"), "utf8");
    document.head.append(style);
    try {
      render(<App />);
      fireEvent.click(screen.getByTestId("home-open"));
      await screen.findByTestId("editor");
      const view = await commands.projectView();
      if (view.status !== "ok" || !view.data) throw new Error("no project");
      const item = view.data.items.find((i) => i.kind === "video")!;
      await act(async () => {
        await commands.updateItem(item.id, JSON.stringify({ denoise: 40 }), [], null);
      });
      mock().denoise = {
        state: "failed",
        progress: null,
        error: "The speech model could not load because its file is damaged; download it again in Settings → Storage.",
      };
      const { container } = render(<DenoiseChip itemId={item.id} amount={40} rev={1} />);
      const chip = await within(container).findByTestId("denoise-chip");
      expect(getComputedStyle(chip).whiteSpace).toBe("normal");
      expect(getComputedStyle(within(chip).getByTestId("denoise-retry")).flexShrink).toBe("0");
    } finally {
      style.remove();
    }
  });
});
