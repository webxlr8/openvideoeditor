import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "./App";

const clips = () => screen.queryAllByTestId("clip");
const tracks = () => screen.queryAllByTestId(/^track-Text/).map((e) => e.getAttribute("data-testid"));

async function editor() {
  render(<App />);
  fireEvent.click(screen.getByTestId("home-open"));
  await screen.findByTestId("editor");
  await waitFor(() => expect(clips().length).toBe(1));
}

describe("a new title or graphic does not land on another", () => {
  it("puts a second title at the same time on a new track above, as one undo step", async () => {
    await editor();
    fireEvent.click(screen.getByTestId("rail-text"));
    const preset = await screen.findByTestId("text-preset-headline");
    fireEvent.click(preset);
    await waitFor(() => expect(clips().length).toBe(2));
    expect(tracks()).toEqual(["track-Text"]);
    fireEvent.click(preset);
    await waitFor(() => expect(clips().length).toBe(3));
    expect(tracks()).toEqual(["track-Text 2", "track-Text"]);
    for (const id of ["track-Text 2", "track-Text"]) expect(within(screen.getByTestId(id)).getAllByTestId("clip").length).toBe(1);
    fireEvent.click(screen.getByTestId("undo"));
    await waitFor(() => expect(clips().length).toBe(2));
    expect(tracks()).toEqual(["track-Text"]);
  });

  it("does the same for a composition over a title", async () => {
    await editor();
    fireEvent.click(screen.getByTestId("rail-text"));
    fireEvent.click(await screen.findByTestId("text-preset-headline"));
    await waitFor(() => expect(clips().length).toBe(2));
    fireEvent.click(screen.getByTestId("rail-motion"));
    fireEvent.click(await screen.findByTestId("motion-blank"));
    await waitFor(() => expect(clips().length).toBe(3));
    expect(within(screen.getByTestId("track-Text 2")).getByTestId("clip").textContent).toContain("Composition");
  });
});
