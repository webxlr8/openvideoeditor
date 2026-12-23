import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { commands, type MockWord } from "./bridge";

const word = (text: string, start: number, filler = false): MockWord => ({
  id: `m@${Math.round(start * 1000)}`,
  text,
  start,
  end: start + 0.4,
  clipId: "c1",
  mediaId: "m",
  sourceStart: start,
  sourceEnd: start + 0.4,
  filler,
  contextFiller: false,
});

async function panel() {
  window.__oveMock!.transcript = {
    words: [word("Hello", 0.2), word("um", 0.8, true), word("everyone.", 1.3), word("Hello", 4.2), word("again.", 4.7)],
    pauses: [{ start: 2.1, end: 3.9 }],
  };
  render(<App />);
  fireEvent.click(screen.getByTestId("home-open"));
  await screen.findByTestId("editor");
  fireEvent.click(screen.getByTestId("rail-transcript"));
  await screen.findByTestId("word-m@200", {}, { timeout: 10_000 });
}

describe("transcript panel (wave)", { timeout: 90_000 }, () => {
  it("Escape closes the fillers review", async () => {
    await panel();
    fireEvent.click(screen.getByTestId("transcript-fillers"));
    await screen.findByTestId("transcript-filler-list");
    fireEvent.keyDown(screen.getByTestId("transcript-fillers"), { key: "Escape" });
    await waitFor(() => expect(screen.queryByTestId("transcript-filler-list")).toBeNull());
  });

  it("clearing the search field drops the old matches", async () => {
    await panel();
    const field = screen.getByTestId("transcript-search");
    fireEvent.change(field, { target: { value: "hello" } });
    fireEvent.submit(field.closest("form")!);
    await screen.findByTestId("transcript-hits");
    await waitFor(() => expect(document.querySelectorAll(".transcript-word.hit").length).toBe(2));
    fireEvent.change(field, { target: { value: "" } });
    await waitFor(() => expect(screen.queryByTestId("transcript-hits")).toBeNull());
    expect(document.querySelectorAll(".transcript-word.hit").length).toBe(0);
  });

  it("a transcript that cannot be read says so and offers a retry, not an endless “Reading…”", async () => {
    const real = commands.transcriptQuery;
    const spy = vi.spyOn(commands, "transcriptQuery").mockImplementation((tool, args) =>
      tool === "get_transcript"
        ? Promise.resolve({ status: "error", error: { code: "io", message: "The transcript store is locked." } })
        : real(tool, args),
    );
    try {
      window.__oveMock!.transcript = { words: [word("Hello", 0.2)], pauses: [] };
      render(<App />);
      fireEvent.click(screen.getByTestId("home-open"));
      await screen.findByTestId("editor");
      fireEvent.click(screen.getByTestId("rail-transcript"));
      await waitFor(() => expect(screen.getByTestId("transcript-message").textContent).toBe("The transcript store is locked."));
      expect(screen.queryByText("Reading the transcript…")).toBeNull();
      spy.mockRestore();
      fireEvent.click(screen.getByTestId("transcript-retry"));
      await screen.findByTestId("word-m@200");
      expect(screen.queryByTestId("transcript-retry")).toBeNull();
      expect(screen.queryByTestId("transcript-message")).toBeNull();
    } finally {
      spy.mockRestore();
    }
  });

  it("untranscribed clips link to the Captions panel, where transcription runs", async () => {
    const spy = vi.spyOn(commands, "transcriptQuery").mockResolvedValue({
      status: "ok",
      data: JSON.stringify({ words: [], untranscribed: ["m1"] }),
    });
    try {
      render(<App />);
      fireEvent.click(screen.getByTestId("home-open"));
      await screen.findByTestId("editor");
      fireEvent.click(screen.getByTestId("rail-transcript"));
      fireEvent.click(await screen.findByTestId("transcript-open-captions"));
      await screen.findByTestId("caption-auto");
    } finally {
      spy.mockRestore();
    }
  });

  it("a cut that fails shows one error toast, not two", async () => {
    await panel();
    vi.spyOn(commands, "transcriptCut").mockResolvedValueOnce({
      status: "error",
      error: { code: "invalid_argument", message: "The timeline changed; preview the cut again." },
    });
    fireEvent.click(screen.getByTestId("transcript-pauses"));
    fireEvent.click(await screen.findByTestId("transcript-apply"));
    await screen.findByTestId("transcript-message");
    await waitFor(() => expect(screen.getAllByTestId("toast").length).toBe(1));
    await new Promise((r) => setTimeout(r, 200));
    expect(screen.getAllByTestId("toast").length).toBe(1);
    expect(screen.getByTestId("transcript-message").textContent).toBe("The timeline changed; preview the cut again.");
  });

  it("a previewed cut takes the focus on Cut, so Enter applies it and Escape cancels it", async () => {
    await panel();
    fireEvent.click(screen.getByTestId("word-m@800"));
    fireEvent.keyDown(screen.getByTestId("word-m@800"), { key: "Delete" });
    const cut = await screen.findByTestId("transcript-apply");
    await waitFor(() => expect(document.activeElement).toBe(cut));
    fireEvent.keyDown(cut, { key: "Escape" });
    await waitFor(() => expect(screen.queryByTestId("transcript-preview")).toBeNull());
  });
});
