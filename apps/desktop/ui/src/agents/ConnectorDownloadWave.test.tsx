// The npm connector Claude's and Codex's chats start through downloads once, as its own step, with progress: in
// the chat before the agent starts, and in the essentials (Settings → Storage).
import { act, configure, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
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

function send(text: string) {
  const composer = screen.getByTestId("composer");
  fireEvent.change(composer, { target: { value: text } });
  fireEvent.keyDown(composer, { key: "Enter" });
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

describe("the connector's first download", { timeout: 60_000 }, () => {
  it("shows its progress in the chat before the agent starts", async () => {
    mock().localAgents = ["claude"];
    mock().onboarding.assistant = "claude";
    mock().agent.stepMs = 60;
    mock().agent.connectorMissing = ["claude"];
    await openChat();
    send("Add a title");
    const line = await screen.findByTestId("chat-connector-download");
    await waitFor(() => expect(line.textContent).toContain("Downloading the connector for Claude (one time)"));
    await waitFor(() => expect(line.textContent).toMatch(/\d+ of about 440 MB/));
    const bar = within(line).getByRole("progressbar");
    await waitFor(() => expect(Number(bar.getAttribute("aria-valuenow"))).toBeGreaterThan(0));
    // Once downloaded, the agent starts and the turn goes on; the next turn downloads nothing.
    await waitFor(() => expect(mock().agent.connectorMissing).toEqual([]));
    await waitFor(() => expect(screen.queryByTestId("chat-connector-download")).toBeNull());
    fireEvent.click(screen.getByTestId("stop"));
    await waitFor(() => expect(screen.queryByTestId("stop")).toBeNull());
  });

  it("shows the download's progress in Settings → Storage's essentials", async () => {
    mock().captions = { installed: ["whisper-base", "onnxruntime"], stepMs: 1 };
    mock().runtime = { installed: true, stepMs: 1 };
    mock().localAgents = ["claude"];
    mock().agent.stepMs = 80;
    mock().agent.connectorMissing = ["claude"];
    render(<App />);
    const row = await screen.findByTestId("essentials-agent-claude");
    fireEvent.click(screen.getByTestId("essentials-download"));
    await waitFor(() => expect(row.textContent).toMatch(/of about 440 MB/));
    expect(within(row).getByRole("progressbar")).toBeTruthy();
  });
});
