// Claude and Codex answer in the chat when nobody chose an assistant, the welcome starts on them, a choice the
// person made is kept, and the picker lists them first.
import { act, configure, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { App } from "../App";
import type { AgentInfo } from "../bindings";
import { Welcome } from "../onboarding/Welcome";
import { AssistantPicker } from "./AssistantPicker";

const mock = () => window.__oveMock!;
// The whole app renders in most of these: slow on a loaded machine.
const SLOW = { timeout: 15_000 };
configure({ asyncUtilTimeout: 15_000 });

async function openChat() {
  render(<App />);
  fireEvent.click(await screen.findByTestId("home-blank", {}, SLOW));
  await screen.findByTestId("editor", {}, SLOW);
  await act(() => new Promise((r) => setTimeout(r, 50)));
  if (!screen.queryByTestId("chat")) fireEvent.click(screen.getByTestId("toggle-chat"));
  return screen.findByTestId("chat", {}, SLOW);
}

beforeEach(() => {
  mock().localAgents = [];
  mock().onboarding.assistant = null;
  const agent = mock().agent;
  agent.hasKey = false;
  agent.stepMs = 5;
  agent.ask = false;
  agent.needsSignIn = false;
  agent.assistantChosen = undefined;
  agent.signedIn = undefined;
  agent.connectorMissing = undefined;
  agent.noNode = undefined;
});

afterEach(() => localStorage.clear());

describe("Claude and Codex by default", { timeout: 60_000 }, () => {
  it("uses Claude when nobody chose and it is installed, without asking for a key", async () => {
    mock().localAgents = ["codex", "claude"];
    mock().agent.assistantChosen = false;
    await openChat();
    expect((await screen.findByTestId("chat-agent-note")).textContent).toContain("Claude answers here");
    expect(screen.queryByTestId("agents-card")).toBeNull();
    expect(screen.queryByTestId("key-card")).toBeNull();
  });

  it("uses Codex when only Codex is installed", async () => {
    mock().localAgents = ["codex", "grok"];
    mock().agent.assistantChosen = false;
    await openChat();
    expect((await screen.findByTestId("chat-agent-note")).textContent).toContain("Codex answers here");
  });

  it("keeps another assistant once it is picked", async () => {
    mock().localAgents = ["claude"];
    mock().agent.assistantChosen = false;
    await openChat();
    expect((await screen.findByTestId("chat-agent-note")).textContent).toContain("Claude answers here");
    fireEvent.click(screen.getByTestId("agent-picker-button"));
    fireEvent.click(screen.getByText("Use the built-in assistant (API key)"));
    // The key was chosen on purpose: Claude no longer takes over, though it is installed.
    expect(await screen.findByTestId("chat-here-claude")).toBeTruthy();
    expect(screen.queryByTestId("chat-agent-note")).toBeNull();
    expect(mock().agent.assistantChosen).toBe(true);
  });

  it("starts the welcome on Claude when nobody chose, and keeps “by hand” once picked there", async () => {
    mock().localAgents = ["claude", "codex"];
    mock().agent.assistantChosen = false;
    let finished: string | null | undefined;
    const { unmount } = render(<Welcome onFinish={(a) => (finished = a)} onSkip={() => {}} />);
    await act(() => new Promise((r) => setTimeout(r, 30)));
    fireEvent.click(screen.getByTestId("welcome-next"));
    await waitFor(() => expect(screen.getByTestId("assistant-claude").getAttribute("aria-checked")).toBe("true"));
    expect(screen.getByTestId("assistant-none").getAttribute("aria-checked")).toBe("false");
    // The person picks "I'll edit by hand": the welcome finishes with it, and the late answer does not undo it.
    fireEvent.click(screen.getByTestId("assistant-none"));
    fireEvent.click(screen.getByTestId("welcome-next"));
    fireEvent.click(screen.getByTestId("welcome-done"));
    expect(finished).toBeNull();
    unmount();
    // Recorded as a choice (App sends finishWelcome), the welcome shown again stays on "by hand".
    mock().agent.assistantChosen = true;
    render(<Welcome assistant={null} onFinish={() => {}} onSkip={() => {}} />);
    await act(() => new Promise((r) => setTimeout(r, 30)));
    fireEvent.click(screen.getByTestId("welcome-next"));
    await screen.findByTestId("assistant-claude");
    expect(screen.getByTestId("assistant-none").getAttribute("aria-checked")).toBe("true");
  });

  it("lists installed Claude and Codex first in the picker", () => {
    const a = (id: string, state: AgentInfo["state"]): AgentInfo => ({
      id,
      name: id,
      vendor: "v",
      state,
      version: null,
      getIt: "https://example.com",
      connectRuns: false,
      connectInstructions: "",
    });
    render(
      <AssistantPicker
        value={null}
        onChange={() => {}}
        agents={[a("grok", "ready"), a("codex", "ready"), a("opencode", "notInstalled"), a("claude", "found")]}
      />,
    );
    const ids = within(screen.getByTestId("assistant-picker"))
      .getAllByRole("radio")
      .map((r) => r.getAttribute("data-testid"));
    expect(ids.slice(0, 3)).toEqual(["assistant-claude", "assistant-codex", "assistant-grok"]);
  });
});
