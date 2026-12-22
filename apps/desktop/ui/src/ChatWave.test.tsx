import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";

async function openBlankProject() {
  render(<App />);
  fireEvent.click(screen.getByTestId("home-blank"));
  await screen.findByTestId("editor");
  await act(() => new Promise((r) => setTimeout(r, 50)));
  if (!screen.queryByTestId("chat")) fireEvent.click(screen.getByTestId("toggle-chat"));
  return screen.findByTestId("composer");
}

/** Gives the log a size (jsdom lays nothing out) and puts its scroll position `fromEnd` pixels above the end. */
function scrollLog(log: HTMLElement, fromEnd: number) {
  Object.defineProperty(log, "scrollHeight", { configurable: true, value: 2000 });
  Object.defineProperty(log, "clientHeight", { configurable: true, value: 500 });
  log.scrollTop = 1500 - fromEnd;
  fireEvent.scroll(log);
  const to = vi.fn();
  log.scrollTo = to;
  return to;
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

  it("keeps the log where the person scrolled to while a reply streams in, and follows it from the end", async () => {
    window.__oveMock!.agent.stepMs = 30;
    const composer = await openBlankProject();
    type(composer, "Add an opening title");
    const log = await screen.findByTestId("chat-log");
    const up = scrollLog(log, 800);
    await waitFor(() => expect(screen.getAllByTestId("tool-chip").length).toBeGreaterThanOrEqual(2), { timeout: 20000 });
    expect(up).not.toHaveBeenCalled();
    // Back at the end, the log follows the reply as it grows.
    const end = scrollLog(log, 0);
    await waitFor(() => expect(end).toHaveBeenCalled(), { timeout: 20000 });
  }, 60000);
});
