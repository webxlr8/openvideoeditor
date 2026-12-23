import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "../App";
import { commands } from "../bridge";

async function panel() {
  render(<App />);
  fireEvent.click(screen.getByTestId("home-open"));
  await screen.findByTestId("editor", {}, { timeout: 10_000 });
  const v = await commands.projectView();
  const m = v.status === "ok" ? v.data?.media[0] : undefined;
  if (!m) throw new Error("no media");
  window.__oveMock!.mediaSearch.result = {
    moments: [],
    spoken: [{ media: m.id, name: "Interview day two, warehouse, camera B.mov", text: "the shelves go up forever", in: 12, out: 15.5, clip: "" }],
    timelines: [],
    files: [],
    index: { visual: "ready", indexed: 1, total: 1, untranscribed: 0 },
  };
  fireEvent.click(screen.getByTestId("rail-media"));
  await screen.findByTestId("media-panel");
  return m;
}

describe("media panel (wave)", { timeout: 90_000 }, () => {
  it("Escape in the search field empties it and brings the media back", async () => {
    await panel();
    const field = screen.getByTestId<HTMLInputElement>("media-search");
    fireEvent.change(field, { target: { value: "shelves" } });
    await screen.findByTestId("media-results", {}, { timeout: 5_000 });
    fireEvent.keyDown(field, { key: "Escape" });
    expect(field.value).toBe("");
    await waitFor(() => expect(screen.queryByTestId("media-results")).toBeNull());
    expect(screen.getAllByTestId("media-card").length).toBeGreaterThan(0);
  });

  it("a spoken match puts its times before the file name, which may be cut short, and names it in full on hover", async () => {
    await panel();
    fireEvent.change(screen.getByTestId("media-search"), { target: { value: "shelves" } });
    const hit = await screen.findByTestId("spoken", {}, { timeout: 5_000 });
    const meta = hit.querySelector(".ms-hit-text > .muted")!;
    expect(meta.textContent?.startsWith("0:12.0–0:15.5")).toBe(true);
    expect(meta.getAttribute("title")).toBe("Interview day two, warehouse, camera B.mov");
    expect(hit.querySelector(".ms-hit-name")!.getAttribute("title")).toBe("the shelves go up forever");
  });

  it("the visual search download prompt takes the focus, and Escape closes it as “Not now” does", async () => {
    const status = window.__oveMock!.mediaSearch.status;
    window.__oveMock!.mediaSearch.status = { ...status, modelInstalled: false, downloadBytes: 375_000_000, indexed: 0, total: 1 };
    try {
      await panel();
      const pill = await screen.findByTestId("index-pill", {}, { timeout: 5_000 });
      pill.focus();
      fireEvent.click(pill);
      const offer = await screen.findByTestId("install-offer");
      await waitFor(() => expect(offer.contains(document.activeElement)).toBe(true));
      fireEvent.keyDown(document.activeElement!, { key: "Escape" });
      await waitFor(() => expect(screen.queryByTestId("install-offer")).toBeNull());
      expect(document.activeElement).toBe(screen.getByTestId("index-pill"));
      expect(window.__oveMock!.calls.some((c) => c.includes("siglip"))).toBe(false);
    } finally {
      window.__oveMock!.mediaSearch.status = status;
    }
  });
});
