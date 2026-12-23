// Node.js missing is said before the person tries to chat with Claude or Codex.
import { act, configure, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { App } from "../App";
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

describe("Node.js missing", { timeout: 60_000 }, () => {
  it("is said before the person tries", async () => {
    mock().localAgents = ["claude"];
    mock().agent.assistantChosen = true;
    mock().agent.noNode = true;
    await openChat();
    const note = await screen.findByTestId("chat-here-needs-node");
    expect(note.textContent).toContain("Chatting here with Claude needs Node.js");
    fireEvent.click(within(note).getByTestId("get-node"));
    expect(mock().calls).toContain("openUrl:https://nodejs.org");
    render(<AssistantPicker value={null} onChange={() => {}} />);
    await waitFor(() =>
      expect(screen.getAllByTestId("assistant-claude").some((r) => r.textContent?.includes("Needs Node.js"))).toBe(
        true,
      ),
    );
  });
});
