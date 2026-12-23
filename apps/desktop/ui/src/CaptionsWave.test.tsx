import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { App } from "./App";
import { setLanguage } from "./i18n";

afterEach(() => setLanguage("en"));

async function captionsPanel() {
  render(<App />);
  fireEvent.click(screen.getByTestId("home-open"));
  await screen.findByTestId("editor", {}, { timeout: 10_000 });
  await waitFor(() => expect(screen.getAllByTestId("clip").length).toBe(1), { timeout: 10_000 });
  fireEvent.click(screen.getByTestId("rail-captions"));
  await screen.findByTestId("caption-auto", {}, { timeout: 10_000 });
}

describe("captions panel (wave)", { timeout: 90_000 }, () => {
  it("sends only limits the native side can read: whole counts of at least 1, a gap of 0–2 s", async () => {
    window.__oveMock!.captions = { installed: ["base"], stepMs: 5 };
    await captionsPanel();
    fireEvent.change(screen.getByTestId("caption-limit-words"), { target: { value: "0" } });
    fireEvent.change(screen.getByTestId("caption-limit-chars"), { target: { value: "-5" } });
    fireEvent.change(screen.getByTestId("caption-limit-lines"), { target: { value: "1.6" } });
    fireEvent.change(screen.getByTestId("caption-limit-gap"), { target: { value: "9" } });
    fireEvent.click(screen.getByTestId("caption-generate"));
    await waitFor(() =>
      expect(window.__oveMock!.calls).toContain(
        'autoCaptionLimits:{"maxWords":null,"maxChars":null,"maxLines":2,"maxGap":2,"case":"asWritten"}',
      ),
    );
  });

  it("a limit field shows the value that will be used once it is left", async () => {
    await captionsPanel();
    const lines = screen.getByTestId<HTMLInputElement>("caption-limit-lines");
    fireEvent.change(lines, { target: { value: "-3" } });
    fireEvent.blur(lines);
    await waitFor(() => expect(lines.value).toBe(""));
    const gap = screen.getByTestId<HTMLInputElement>("caption-limit-gap");
    fireEvent.change(gap, { target: { value: "5" } });
    fireEvent.blur(gap);
    await waitFor(() => expect(gap.value).toBe("2"));
  });

  it("a caption added at the playhead has its placeholder words in the interface language", async () => {
    await captionsPanel();
    setLanguage("en-XA");
    const before = screen.queryAllByTestId("caption-line").length;
    fireEvent.click(screen.getByTestId("caption-add"));
    await waitFor(() => expect(screen.queryAllByTestId("caption-line").length).toBe(before + 1));
    const values = screen.getAllByTestId("caption-line").map((l) => l.querySelector("textarea")!.value);
    expect(values).not.toContain("Your words here");
  });

  it("the replace switch and the style scope chips say whether they are on", async () => {
    await captionsPanel();
    const replace = screen.getByTestId("caption-replace");
    expect(replace.getAttribute("role")).toBe("switch");
    expect(replace.getAttribute("aria-checked")).toBe("true");
    fireEvent.click(replace);
    await waitFor(() => expect(replace.getAttribute("aria-checked")).toBe("false"));
    expect(screen.getByTestId("caption-style-all").getAttribute("aria-pressed")).toBe("true");
  });
});
