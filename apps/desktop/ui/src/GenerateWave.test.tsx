// The Generate panel and the AI action card, found in the UI pass before the alpha.
import { configure, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "./App";
import { askAiAction, loadClipActions } from "./ai/aiActions";
import { commands } from "./bridge";

// The app takes its time to answer on a busy machine.
configure({ asyncUtilTimeout: 10_000 });

async function openEditor() {
  render(<App />);
  fireEvent.click(screen.getByTestId("home-open"));
  await screen.findByTestId("editor");
}

async function saveFalKey() {
  await commands.setProviderKey("fal", "fal-key-0123456789abcdef");
}

const calls = () => window.__oveMock!.calls;

async function readyToGenerate() {
  await openEditor();
  await saveFalKey();
  fireEvent.click(screen.getByTestId("rail-generate"));
  await screen.findByTestId("gen-prompt");
  await waitFor(() => expect(screen.queryByTestId("key-fal")).toBeNull());
  fireEvent.change(screen.getByTestId("gen-prompt"), { target: { value: "A lighthouse at dawn" } });
  await screen.findByTestId("gen-estimate");
  return screen.getByTestId<HTMLButtonElement>("gen-start");
}

/** The AI action card for upscaling the project's first video clip. */
async function upscaleCard(withKey = true) {
  await openEditor();
  if (withKey) await saveFalKey();
  else await commands.clearProviderKey("fal");
  const v = await commands.projectView();
  if (v.status !== "ok" || !v.data) throw new Error("no project");
  const clip = v.data.items.find((i) => i.kind === "video")!;
  const actions = await loadClipActions(clip.id);
  askAiAction({ itemId: clip.id, itemName: clip.name, action: actions.find((a) => a.kind === "upscale")!, audio: [] });
  await screen.findByTestId("ai-estimate");
  return screen.getByTestId<HTMLButtonElement>("ai-start");
}

// Spending needs a deliberate second action: holding Enter on Generate (the key repeats, and every repeat clicks) or
// double-clicking Start on the AI action card confirmed the spend at once.
describe("spending on Generate and the AI action card", () => {
  it("a held Enter on Generate does not confirm the spend", async () => {
    const button = await readyToGenerate();
    fireEvent.click(button);
    expect(button.textContent).toContain("Confirm: spend");
    // The key repeats while it is held: the browser would click again unless the repeat is cancelled.
    const repeat = fireEvent.keyDown(button, { key: "Enter", repeat: true });
    expect(repeat).toBe(false);
    // A fresh press is the person's own confirmation and goes through.
    expect(fireEvent.keyDown(button, { key: "Enter" })).toBe(true);
  });

  it("the second click of a double-click on the AI action card's Start does not confirm the spend", async () => {
    const button = await upscaleCard();
    fireEvent.click(button, { detail: 1 });
    fireEvent.click(button, { detail: 2 });
    expect(button.textContent).toContain("Confirm: spend");
    await new Promise((r) => setTimeout(r, 50));
    expect(calls().some((c) => c.startsWith("startAction"))).toBe(false);
    // A separate click confirms.
    fireEvent.click(button, { detail: 1 });
    await waitFor(() => expect(calls().some((c) => c.startsWith("startAction:upscale"))).toBe(true));
  });

  it("a held Enter on the AI action card's Start does not confirm the spend", async () => {
    const button = await upscaleCard();
    fireEvent.click(button);
    expect(fireEvent.keyDown(button, { key: "Enter", repeat: true })).toBe(false);
  });
});

describe("the Generate panel's fields", () => {
  it("names the prompt for what it is, not by its example", async () => {
    await openEditor();
    fireEvent.click(screen.getByTestId("rail-generate"));
    expect(await screen.findByRole("textbox", { name: "Prompt" })).toBe(screen.getByTestId("gen-prompt"));
  });

  it("names the voice field Voice (not Voice List)", async () => {
    await openEditor();
    await commands.clearProviderKey("elevenlabs");
    fireEvent.click(screen.getByTestId("rail-generate"));
    fireEvent.click(await screen.findByTestId("gen-kind-voice"));
    expect(await screen.findByRole("textbox", { name: "Voice" })).toBeTruthy();
  });

  it("saves a pasted key with Enter", async () => {
    await openEditor();
    await commands.clearProviderKey("fal");
    fireEvent.click(screen.getByTestId("rail-generate"));
    const field = await screen.findByLabelText("fal.ai API key");
    const saves = () => calls().filter((c) => c === "setProviderKey:fal").length;
    const before = saves();
    fireEvent.change(field, { target: { value: "fal-key-0123456789abcdef" } });
    fireEvent.keyDown(field, { key: "Enter" });
    await waitFor(() => expect(screen.queryByTestId("key-fal")).toBeNull());
    expect(saves()).toBe(before + 1);
  });

  it("names each job's Cancel button after its job", async () => {
    window.__oveMock!.generationMs = 60_000;
    try {
      const button = await readyToGenerate();
      fireEvent.click(button);
      fireEvent.click(button);
      expect(await screen.findByRole("button", { name: "Cancel “A lighthouse at dawn”" })).toBeTruthy();
    } finally {
      window.__oveMock!.generationMs = undefined;
    }
  });
});

// Without the provider's key, the card let the person confirm the spend and only then said a key was missing.
describe("the AI action card without the provider's key", () => {
  it("asks for the key before the spend can be confirmed, and goes on once it is saved", async () => {
    const button = await upscaleCard(false);
    const card = screen.getByTestId("ai-action-card");
    const entry = await within(card).findByTestId("key-fal");
    expect(button.disabled).toBe(true);
    fireEvent.change(within(entry).getByLabelText("fal.ai API key"), { target: { value: "fal-key-0123456789abcdef" } });
    fireEvent.click(within(entry).getByText("Save"));
    await waitFor(() => expect(within(card).queryByTestId("key-fal")).toBeNull());
    expect(button.disabled).toBe(false);
  });
});
