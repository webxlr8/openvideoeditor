import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "./App";
import { commands } from "./bridge";

/** The editor with the Audio panel open and two speakers found in the sample clip's media. */
async function speakers() {
  render(<App />);
  fireEvent.click(screen.getByTestId("home-open"));
  await screen.findByTestId("editor", {}, { timeout: 10_000 });
  await waitFor(() => expect(screen.getAllByTestId("clip").length).toBe(1), { timeout: 10_000 });
  const view = await commands.projectView();
  if (view.status !== "ok" || !view.data) throw new Error("no project");
  const media = view.data.media[0].id;
  window.__oveMock!.speakers.modelInstalled = true;
  window.__oveMock!.speakers.found = {
    speakers: [
      { id: "S1", name: "Ana", color: "#e5484d" },
      { id: "S2", name: "Ben", color: "#3e63dd" },
    ],
    media: { [media]: [[0, 2, "S1"], [2, 4, "S2"]] },
  };
  fireEvent.click(screen.getByTestId("rail-audio"));
  await screen.findByTestId("speakers", {}, { timeout: 10_000 });
}

describe("speakers section (wave)", { timeout: 90_000 }, () => {
  it("Escape closes a merge or split choice and gives the focus back to its button", async () => {
    await speakers();
    fireEvent.click(screen.getByTestId("speakers-identify"));
    await screen.findByTestId("speaker-S1", {}, { timeout: 10_000 });
    fireEvent.click(screen.getByTestId("speaker-merge-S1"));
    const into = await screen.findByTestId("speaker-merge-into-S2");
    into.focus();
    fireEvent.keyDown(into, { key: "Escape" });
    await waitFor(() => expect(screen.queryByTestId("speaker-merge-pick")).toBeNull());
    expect(document.activeElement).toBe(screen.getByTestId("speaker-merge-S1"));
    fireEvent.click(screen.getByTestId("speaker-split-S2"));
    await screen.findByTestId("speaker-split-pick");
    fireEvent.keyDown(screen.getByTestId("speaker-split-S2"), { key: "Escape" });
    await waitFor(() => expect(screen.queryByTestId("speaker-split-pick")).toBeNull());
  });

  it("each speaker's Merge and Split buttons are named after the speaker", async () => {
    await speakers();
    fireEvent.click(screen.getByTestId("speakers-identify"));
    await screen.findByTestId("speaker-S1", {}, { timeout: 10_000 });
    expect(screen.getByRole("button", { name: "Merge Ana…" })).toBe(screen.getByTestId("speaker-merge-S1"));
    expect(screen.getByRole("button", { name: "Split Ben…" })).toBe(screen.getByTestId("speaker-split-S2"));
  });

  it("a failed search for speakers shows one error toast, not two", async () => {
    await speakers();
    // The view says the model is there; the native side finds it gone when asked.
    window.__oveMock!.speakers.modelInstalled = false;
    fireEvent.click(screen.getByTestId("speakers-identify"));
    await screen.findByTestId("toast", {}, { timeout: 10_000 });
    await new Promise((r) => setTimeout(r, 300));
    expect(screen.getAllByTestId("toast").length).toBe(1);
  });
});
