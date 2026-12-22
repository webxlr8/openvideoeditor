import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { App } from "./App";

async function openBlankProject() {
  render(<App />);
  fireEvent.click(screen.getByTestId("home-blank"));
  await screen.findByTestId("editor");
  await act(() => new Promise((r) => setTimeout(r, 50)));
  if (!screen.queryByTestId("chat")) fireEvent.click(screen.getByTestId("toggle-chat"));
  return screen.findByTestId("composer");
}

function type(el: HTMLElement, text: string) {
  fireEvent.change(el, { target: { value: text } });
  fireEvent.keyDown(el, { key: "Enter" });
}

beforeEach(() => {
  window.__oveMock!.localAgents = [];
  window.__oveMock!.onboarding.assistant = null;
  const agent = window.__oveMock!.agent;
  agent.hasKey = true;
  agent.stepMs = 5;
  agent.ask = false;
  agent.keyWorks = true;
  agent.turnCost = undefined;
  agent.needsSignIn = false;
});

describe("Chat panel", () => {
  it("Enter sends nothing while no assistant is set up, as the disabled Send button says", async () => {
    window.__oveMock!.agent.hasKey = false;
    const composer = await openBlankProject();
    await screen.findByTestId("key-card", {}, { timeout: 5000 });
    type(composer, "Cut the intro");
    // The words wait in the input; nothing went to the assistant to come back as an error later.
    expect((composer as HTMLTextAreaElement).value).toBe("Cut the intro");
    fireEvent.change(screen.getByTestId("key-input"), { target: { value: "sk-ant-test-0123456789" } });
    fireEvent.click(screen.getByTestId("key-save"));
    await screen.findByTestId("key-check", {}, { timeout: 5000 });
    expect(screen.queryByTestId("msg-user")).toBeNull();
    expect(screen.queryByTestId("msg-error")).toBeNull();
  }, 30000);
});
