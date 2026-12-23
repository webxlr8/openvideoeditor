// Sign-in before the first message: the chat asks the agent whether the person is signed in and says so up
// front, and the note goes away once they have signed in.
import { act, configure, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { App } from "../App";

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

describe("sign-in before the first message", { timeout: 60_000 }, () => {
  it("shows the card up front, and clears it once signed in", async () => {
    mock().localAgents = ["claude"];
    mock().onboarding.assistant = "claude";
    mock().agent.signedIn = false;
    await openChat();
    const card = await screen.findByTestId("chat-sign-in-first");
    expect(card.textContent).toContain("Claude needs you to sign in before it can answer here");
    fireEvent.click(screen.getByTestId("chat-sign-in-first-terminal"));
    expect(mock().calls).toContain("openAgentTerminal:claude");
    // Signed in in Terminal: back in the app, the card goes away.
    mock().agent.signedIn = true;
    act(() => {
      window.dispatchEvent(new Event("focus"));
    });
    await waitFor(() => expect(screen.queryByTestId("chat-sign-in-first")).toBeNull());
    expect(screen.queryByTestId("chat-sign-in")).toBeNull();
  });
});
