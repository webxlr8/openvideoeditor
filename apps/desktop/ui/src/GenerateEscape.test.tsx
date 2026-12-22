// Escape takes back the spend confirmation of Generate, as Cancel does. Found in the app audit: after the first click
// turned Generate into "Confirm: spend ≈ $…", Escape left it armed.
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "./App";

async function readyToGenerate() {
  render(<App />);
  fireEvent.click(screen.getByTestId("home-open"));
  await screen.findByTestId("editor");
  fireEvent.click(screen.getByTestId("rail-generate"));
  await screen.findByTestId("gen-prompt");
  // The mock keeps a saved key for the rest of the file.
  const keyBox = await screen.findByTestId("key-fal").catch(() => null);
  if (keyBox) {
    fireEvent.change(keyBox.querySelector("input")!, { target: { value: "fal-key-0123456789abcdef" } });
    fireEvent.click(screen.getByText("Save"));
    await waitFor(() => expect(screen.queryByTestId("key-fal")).toBeNull());
  }
  fireEvent.change(screen.getByTestId("gen-prompt"), { target: { value: "A lighthouse at dawn" } });
  await screen.findByTestId("gen-estimate");
  return screen.getByTestId<HTMLButtonElement>("gen-start");
}

describe("the spend confirmation of Generate and Escape", () => {
  it("goes back to Generate on Escape, and nothing is spent", async () => {
    const button = await readyToGenerate();
    fireEvent.click(button, { detail: 1 });
    expect(button.textContent).toContain("Confirm: spend");
    act(() => void fireEvent.keyDown(window, { key: "Escape" }));
    expect(button.textContent).not.toContain("Confirm: spend");
    expect(window.__oveMock!.calls.some((c) => c.startsWith("startGeneration"))).toBe(false);
  });
});
