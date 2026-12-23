// Settings → Assistant said the assistant uses an API key ("not set yet") while Claude was answering in the chat, and
// had no way to change it, though the welcome says "You can change this later in Settings".
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { commands } from "./bridge";
import { Settings } from "./Settings";

const mock = () => window.__oveMock!;
const checked = (id: string) => screen.getByTestId(id).getAttribute("aria-checked");

async function openAssistant() {
  render(<Settings onError={vi.fn()} initialSection="assistant" />);
  await screen.findByTestId("assistant-claude", {}, { timeout: 10_000 });
}

beforeEach(() => {
  mock().localAgents = ["claude", "codex"];
  mock().onboarding.assistant = null;
  mock().agent.hasKey = false;
  mock().agent.assistantChosen = false;
});

describe("Settings, Assistant", { timeout: 30_000 }, () => {
  it("shows who answers in the chat and changes it", async () => {
    await openAssistant();
    expect(checked("assistant-claude")).toBe("true");
    fireEvent.click(screen.getByTestId("assistant-codex"));
    await waitFor(() => expect(checked("assistant-codex")).toBe("true"));
    expect(checked("assistant-claude")).toBe("false");
    const status = await commands.agentStatus();
    expect(status.status === "ok" && status.data.assistant).toBe("codex");
    // The choice is kept, not only shown.
    cleanup();
    await openAssistant();
    expect(checked("assistant-codex")).toBe("true");
  });

  it("can turn the assistant off", async () => {
    await openAssistant();
    fireEvent.click(screen.getByTestId("assistant-none"));
    await waitFor(() => expect(checked("assistant-none")).toBe("true"));
    const status = await commands.agentStatus();
    expect(status.status === "ok" && status.data.assistant).toBeNull();
  });
});
