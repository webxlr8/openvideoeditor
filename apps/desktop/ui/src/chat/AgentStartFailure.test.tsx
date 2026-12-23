import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { App } from "../App";

const mock = () => window.__oveMock!;

describe("a message the agent could not start on", () => {
  afterEach(() => {
    mock().agent.startError = undefined;
    mock().agent.hasKey = true;
    mock().onboarding.assistant = null;
  });

  it("shows the command as code and does not say it used the plan", async () => {
    mock().agent.hasKey = false;
    mock().localAgents = ["claude"];
    mock().agent.startError = "Claude needs you to sign in. Open Terminal, run `claude` and sign in there, then send your message again.";
    render(<App />);
    fireEvent.click(screen.getByTestId("home-blank"));
    await screen.findByTestId("editor");
    await act(() => new Promise((r) => setTimeout(r, 50)));
    if (!screen.queryByTestId("chat")) fireEvent.click(screen.getByTestId("toggle-chat"));
    fireEvent.click(await screen.findByTestId("chat-here-claude"));
    await screen.findByTestId("chat-agent-note");
    const composer = screen.getByTestId("composer");
    fireEvent.change(composer, { target: { value: "Add an opening title" } });
    fireEvent.keyDown(composer, { key: "Enter" });
    const chat = screen.getByTestId("chat");
    await waitFor(() => expect(within(chat).getByText("claude", { selector: "code" })).toBeTruthy());
    expect(chat.textContent).toContain("run claude and sign in there");
    expect(chat.textContent).not.toContain("`");
    expect(chat.textContent).not.toContain("uses your Claude plan");
  });
});
