// Remove Silences (Shift+S), found in the UI pass before the alpha: the editor hands the shortcut on to the Transcript
// panel as a menu action, heard that hand-off itself and handed it on again, until the stack ran out; with the panel
// open, each copy ran another search for pauses.
import { configure, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "./App";

// The app takes its time to answer on a busy machine.
configure({ asyncUtilTimeout: 10_000 });

const pauseSearches = () => window.__oveMock!.calls.filter((c) => c === "transcriptQuery:remove_silence").length;

describe("Remove Silences from the keyboard", () => {
  it("searches for pauses once per press, with the Transcript panel open", async () => {
    render(<App />);
    fireEvent.click(screen.getByTestId("home-open"));
    await screen.findByTestId("editor");
    fireEvent.click(screen.getByTestId("rail-transcript"));
    await screen.findByTestId("transcript-panel");
    const before = pauseSearches();
    fireEvent.keyDown(window, { key: "S", code: "KeyS", shiftKey: true });
    await waitFor(() => expect(pauseSearches()).toBeGreaterThan(before));
    await new Promise((r) => setTimeout(r, 100));
    expect(pauseSearches() - before).toBe(1);
  });
});
