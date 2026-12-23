import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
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

  it("keeps a running turn in its own chat while the person opens another one", async () => {
    const composer = await openBlankProject();
    type(composer, "Switch test first chat");
    await screen.findByTestId("turn-usage", {}, { timeout: 20000 });
    fireEvent.click(screen.getByTestId("new-chat"));
    window.__oveMock!.agent.stepMs = 30;
    type(screen.getByTestId("composer"), "Switch test second chat");
    await waitFor(() => expect(screen.getAllByTestId("tool-chip").length).toBeGreaterThan(0), { timeout: 20000 });
    fireEvent.click(screen.getByTestId("chat-history-button"));
    fireEvent.click(within(screen.getByTestId("chat-history-menu")).getByText("Switch test first chat"));
    await waitFor(() => expect(screen.queryByTestId("stop")).toBeNull(), { timeout: 30000 });
    await act(() => new Promise((r) => setTimeout(r, 100)));
    // The open chat shows its own turn only: nothing streamed in from the other, and it did not come back.
    expect(screen.getAllByTestId("msg-user").map((m) => m.textContent)).toEqual(["Switch test first chat"]);
    expect(screen.getAllByTestId("turn-usage").length).toBe(1);
    fireEvent.click(screen.getByTestId("chat-history-button"));
    expect(screen.getByTestId("chat-history-menu").textContent).toMatch(/Switch test first chat\s*open/);
  }, 90000);

  it("opening another chat leaves the last turn's footer with its own chat", async () => {
    const composer = await openBlankProject();
    type(composer, "Footer test first chat");
    await screen.findByTestId("chat-footer", {}, { timeout: 20000 });
    fireEvent.click(screen.getByTestId("new-chat"));
    type(screen.getByTestId("composer"), "Footer test second chat");
    await screen.findByTestId("chat-footer", {}, { timeout: 20000 });
    fireEvent.click(screen.getByTestId("chat-history-button"));
    fireEvent.click(within(screen.getByTestId("chat-history-menu")).getByText("Footer test first chat"));
    await waitFor(() => expect(screen.getByTestId("msg-user").textContent).toBe("Footer test first chat"));
    expect(screen.queryByTestId("chat-footer")).toBeNull();
  }, 90000);
});

