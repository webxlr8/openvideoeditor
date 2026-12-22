// Generating spends money only after a deliberate second click: the first click on Generate turns the same button into
// "Confirm: spend ≈ $…". Found in the app audit: a double-click on Generate is two clicks on that spot, so the second
// half of the double-click confirmed the spend before the price could be read.
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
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

const started = () => window.__oveMock!.calls.some((c) => c.startsWith("startGeneration"));

describe("the spend confirmation of Generate", () => {
  it("is not given by the second click of a double-click", async () => {
    const button = await readyToGenerate();
    fireEvent.click(button, { detail: 1 });
    fireEvent.click(button, { detail: 2 });
    fireEvent.doubleClick(button, { detail: 2 });
    expect(button.textContent).toContain("Confirm: spend");
    await new Promise((r) => setTimeout(r, 50));
    expect(started()).toBe(false);
  });

  it("is given by a separate click on Confirm", async () => {
    const button = await readyToGenerate();
    fireEvent.click(button, { detail: 1 });
    fireEvent.click(button, { detail: 1 });
    await waitFor(() => expect(window.__oveMock!.calls).toContain("startGeneration:image"));
  });
});
