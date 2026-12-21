// Removing a saved API key asks first and names the key: one click on Remove (the chat's model menu, Settings → API
// keys) used to delete it at once.
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { App } from "./App";
import { commands } from "./bridge";
import { Settings } from "./Settings";

beforeEach(() => {
  window.__oveMock!.localAgents = [];
  window.__oveMock!.onboarding.assistant = null;
  window.__oveMock!.agent.hasKey = true;
  window.__oveMock!.agent.keyWorks = true;
});

async function anthropicKeySaved() {
  const s = await commands.agentStatus();
  return s.status === "ok" && s.data.hasKey;
}

async function openaiKeySaved() {
  const r = await commands.generationCatalog();
  const catalog = JSON.parse(r) as { keys: { provider: string; hasKey: boolean }[] };
  return catalog.keys.find((k) => k.provider === "openai")?.hasKey ?? false;
}

describe("removing an API key", () => {
  it("asks before the chat's model menu removes the Anthropic key", async () => {
    render(<App />);
    fireEvent.click(screen.getByTestId("home-blank"));
    await screen.findByTestId("editor");
    await act(() => new Promise((r) => setTimeout(r, 50)));
    if (!screen.queryByTestId("chat")) fireEvent.click(screen.getByTestId("toggle-chat"));
    fireEvent.click(await screen.findByTestId("agent-picker-button"));
    fireEvent.click(screen.getByTestId("agent-picker-item-forget"));
    const confirm = await screen.findByTestId("key-remove-confirm");
    expect(confirm.textContent).toContain("Remove the Anthropic API key saved on this computer?");
    expect(await anthropicKeySaved()).toBe(true);

    fireEvent.click(within(confirm).getByTestId("key-remove-cancel"));
    expect(screen.queryByTestId("key-remove-confirm")).toBeNull();
    expect(await anthropicKeySaved()).toBe(true);

    fireEvent.click(screen.getByTestId("agent-picker-button"));
    fireEvent.click(screen.getByTestId("agent-picker-item-forget"));
    fireEvent.click(within(await screen.findByTestId("key-remove-confirm")).getByTestId("key-remove-yes"));
    await waitFor(async () => expect(await anthropicKeySaved()).toBe(false));
  });

  it("asks before Settings → API keys removes the Anthropic key", async () => {
    render(<Settings onError={() => {}} initialSection="keys" />);
    const anthropic = await screen.findByTestId("key-anthropic");
    fireEvent.click(within(anthropic).getByRole("button", { name: "Remove" }));
    const confirm = await screen.findByTestId("key-remove-confirm");
    expect(confirm.textContent).toContain("Remove the Anthropic API key saved on this computer?");
    expect(await anthropicKeySaved()).toBe(true);

    fireEvent.click(within(confirm).getByTestId("key-remove-yes"));
    await waitFor(async () => expect(await anthropicKeySaved()).toBe(false));
    await waitFor(() => expect(screen.getByTestId("key-anthropic").textContent).toContain("no key"));
  });

  it("asks before Settings → API keys removes a generation key", async () => {
    await commands.setProviderKey("openai", "sk-openai-test-0123456789");
    render(<Settings onError={() => {}} initialSection="keys" />);
    const box = await screen.findByTestId("key-openai");
    fireEvent.click(within(box).getByRole("button", { name: "Remove" }));
    const confirm = within(box).getByTestId("key-remove-confirm");
    expect(confirm.textContent).toContain("Remove the OpenAI API key saved on this computer?");
    expect(await openaiKeySaved()).toBe(true);

    fireEvent.click(within(confirm).getByTestId("key-remove-cancel"));
    expect(within(box).queryByTestId("key-remove-confirm")).toBeNull();
    expect(await openaiKeySaved()).toBe(true);

    fireEvent.click(within(box).getByRole("button", { name: "Remove" }));
    fireEvent.click(within(box).getByTestId("key-remove-yes"));
    await waitFor(async () => expect(await openaiKeySaved()).toBe(false));
  });
});
