// The aspect-mismatch prompt (add-workspace-modes-and-background-access task 4.1), in the editor against the browser
// mock: a never-chosen aspect follows the first clip silently; a chosen one prompts inline (keep, switch as one
// undoable revision, don't ask again).

import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "../App";
import { getPreferences, initPreferences } from "../prefs/store";
import { aspectDecision, clipAspect } from "./Aspect";

async function blankProject() {
  render(<App />);
  await act(() => initPreferences());
  fireEvent.click(screen.getByTestId("home-blank"));
  await screen.findByTestId("project-bar");
}

async function nextBlank() {
  fireEvent.click(screen.getByTestId("go-home"));
  fireEvent.click(await screen.findByTestId("home-blank"));
  await waitFor(() => expect(screen.queryAllByText("Vertical phone.mov")).toHaveLength(0));
  await screen.findByTestId("project-bar");
}

const aspect = () => screen.getByTestId("aspect-button").textContent;

function chooseAspect(a: string) {
  fireEvent.click(screen.getByTestId("aspect-button"));
  fireEvent.click(screen.getByTestId(`aspect-item-${a}`));
}

async function importVertical() {
  window.__oveMock!.importDialogPaths = ["/mock/Vertical phone.mov"];
  fireEvent.click(screen.getByTestId("import"));
  await waitFor(() => expect(screen.getAllByText("Vertical phone.mov").length).toBeGreaterThan(0));
}

describe("aspect-mismatch prompt (4.1)", () => {
  it("adopts the first clip's shape with no prompt when the aspect was never chosen", async () => {
    await blankProject();
    expect(aspect()).toContain("16:9");
    await importVertical();
    await waitFor(() => expect(aspect()).toContain("9:16"));
    expect(screen.queryByTestId("aspect-prompt")).toBeNull();
  });

  it("prompts when the aspect was chosen; Switch is one revision that Undo reverts", async () => {
    await blankProject();
    chooseAspect("16:9");
    await waitFor(() => expect(getPreferences().aspectChosen).toHaveLength(1));
    await importVertical();
    const prompt = await screen.findByTestId("aspect-prompt");
    expect(prompt.textContent).toContain("This clip is 9:16; the project is 16:9.");
    // Non-blocking: the clip is already on the timeline and the aspect is unchanged.
    expect(aspect()).toContain("16:9");
    fireEvent.click(screen.getByTestId("aspect-switch"));
    await waitFor(() => expect(aspect()).toContain("9:16"));
    expect(screen.queryByTestId("aspect-prompt")).toBeNull();
    fireEvent.keyDown(window, { key: "z", ctrlKey: true });
    await waitFor(() => expect(aspect()).toContain("16:9"));
    // The clip stays: Undo took back the aspect change only.
    expect(screen.getAllByText("Vertical phone.mov").length).toBeGreaterThan(0);
  });

  it("Keep leaves the aspect; Don't ask again stops the prompt", async () => {
    await blankProject();
    chooseAspect("16:9");
    await importVertical();
    fireEvent.click(await screen.findByTestId("aspect-keep"));
    expect(screen.queryByTestId("aspect-prompt")).toBeNull();
    expect(aspect()).toContain("16:9");
    expect(getPreferences().aspectPrompt).toBe(true);

    // Another project: Don't ask again.
    await nextBlank();
    chooseAspect("16:9");
    await importVertical();
    fireEvent.click(await screen.findByTestId("aspect-never"));
    await waitFor(() => expect(getPreferences().aspectPrompt).toBe(false));
    expect(aspect()).toContain("16:9");

    // A third one: no prompt, and the chosen aspect stays.
    await nextBlank();
    chooseAspect("16:9");
    await importVertical();
    expect(screen.queryByTestId("aspect-prompt")).toBeNull();
    expect(aspect()).toContain("16:9");
  });
});

describe("aspect decisions", () => {
  const view = (id: string, aspectRatio: string, items: { id: string; kind: string; mediaId?: string }[], w = 1080, h = 1920) =>
    ({
      id,
      aspectRatio,
      items: items.map((i) => ({ ...i, mediaId: i.mediaId ?? null })),
      media: [{ id: "m1", width: w, height: h }],
    }) as never;

  it("adopts, prompts, or stays quiet", () => {
    const empty = view("p", "16:9", []);
    const one = view("p", "16:9", [{ id: "a", kind: "video", mediaId: "m1" }]);
    expect(aspectDecision(empty, one, [], true)).toEqual({ kind: "adopt", aspect: "9:16" });
    expect(aspectDecision(empty, one, ["p"], true)).toEqual({ kind: "prompt", projectId: "p", current: "16:9", clip: "9:16" });
    // Don't ask again.
    expect(aspectDecision(empty, one, ["p"], false)).toBeNull();
    // The timeline already had a picture clip.
    const two = view("p", "16:9", [{ id: "a", kind: "video", mediaId: "m1" }, { id: "b", kind: "video", mediaId: "m1" }]);
    expect(aspectDecision(one, two, ["p"], true)).toBeNull();
    // Same shape; audio only.
    expect(aspectDecision(empty, view("p", "16:9", [{ id: "a", kind: "video", mediaId: "m1" }], 1920, 1080), [], true)).toBeNull();
    expect(aspectDecision(empty, view("p", "16:9", [{ id: "a", kind: "audio", mediaId: "m1" }]), [], true)).toBeNull();
    expect(clipAspect(1080, 1350)).toBe("4:5");
    expect(clipAspect(2048, 858)).toBeNull();
  });
});
