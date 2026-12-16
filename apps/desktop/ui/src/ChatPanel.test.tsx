import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { App } from "./App";
import { MarkdownLite } from "./ChatPanel";

async function openBlankProject() {
  render(<App />);
  fireEvent.click(screen.getByTestId("home-blank"));
  await screen.findByTestId("editor");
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
  agent.integrationAsk = undefined;
  agent.integrationAnswers = [];
});

describe("ChatPanel", () => {
  it("chats through an installed agent: no key needed, the plan instead of a price, back to the key", async () => {
    window.__oveMock!.agent.hasKey = false;
    window.__oveMock!.localAgents = ["claude"];
    render(<App />);
    fireEvent.click(screen.getByTestId("home-blank"));
    await screen.findByTestId("editor");
    await act(() => new Promise((r) => setTimeout(r, 50)));
    if (!screen.queryByTestId("chat")) fireEvent.click(screen.getByTestId("toggle-chat"));
    fireEvent.click(await screen.findByTestId("chat-here-claude"));
    expect((await screen.findByTestId("chat-agent-note")).textContent).toContain("Claude answers here");
    expect(screen.getByTestId("agent-picker-button").textContent).toContain("Claude");
    type(screen.getByTestId("composer"), "Add an opening title");
    const usage = await screen.findByTestId("turn-usage", {}, { timeout: 3000 });
    expect(usage.textContent).toMatch(/uses your Claude plan/);
    expect(usage.textContent).not.toContain("$");
    expect((await screen.findByTestId("chat-footer")).textContent).toMatch(/uses your Claude plan/);
    // A turn on the person's plan is not spend: no cost line in the header.
    expect(screen.queryByTestId("chat-usage")).toBeNull();
    // The installed Claude can also be started in a terminal on this project (add-agent-cli-and-mcp 3.5).
    fireEvent.click(await screen.findByTestId("chat-terminal-button"));
    expect(screen.queryByTestId("chat-terminal-item-codex")).toBeNull();
    fireEvent.click(screen.getByTestId("chat-terminal-item-claude"));
    expect(window.__oveMock!.calls).toContain("openAgentTerminal:claude");
    // Back to the built-in assistant: without a key, the card asks how to chat again.
    fireEvent.click(screen.getByTestId("agent-picker-button"));
    fireEvent.click(screen.getByText("Use the built-in assistant (API key)"));
    expect(await screen.findByTestId("chat-here-claude")).toBeTruthy();
  });

  it("switches from Claude to Codex in the picker, and says what each may do outside the app", async () => {
    window.__oveMock!.agent.hasKey = false;
    window.__oveMock!.localAgents = ["claude", "codex"];
    window.__oveMock!.onboarding.assistant = "claude";
    await openBlankProject();
    if (!screen.queryByTestId("chat")) fireEvent.click(screen.getByTestId("toggle-chat"));
    expect((await screen.findByTestId("chat-agent-note")).textContent).toContain("it gets no files and no terminal");
    fireEvent.click(screen.getByTestId("agent-picker-button"));
    expect(screen.getByTestId("agent-picker-item-agent:claude").textContent).toContain("✓");
    fireEvent.click(screen.getByTestId("agent-picker-item-agent:codex"));
    await waitFor(() => expect(screen.getByTestId("agent-picker-button").textContent).toContain("Codex"));
    const note = screen.getByTestId("chat-agent-note").textContent;
    expect(note).toContain("Codex answers here");
    expect(note).toContain("Its own settings decide whether it may also read files or run commands");
    expect(note).not.toContain("no terminal");
  });

  it("asks for a sign-in with a button that opens the agent in Terminal", async () => {
    window.__oveMock!.agent.hasKey = false;
    window.__oveMock!.agent.needsSignIn = true;
    window.__oveMock!.localAgents = ["claude"];
    window.__oveMock!.onboarding.assistant = "claude";
    await openBlankProject();
    const note = await screen.findByTestId("chat-sign-in");
    expect(note.textContent).toContain("Claude needs you to sign in");
    fireEvent.click(screen.getByTestId("chat-sign-in-terminal"));
    expect(window.__oveMock!.calls).toContain("openAgentTerminal:claude");
  });

  it("streams a turn: text, tool chips, a timeline edit and a cost footer", async () => {
    const composer = await openBlankProject();
    type(composer, "Add an opening title");
    expect(screen.getByTestId("msg-user").textContent).toBe("Add an opening title");
    expect(await screen.findByTestId("stop")).toBeTruthy();
    await waitFor(() => expect(screen.getAllByTestId("tool-chip").length).toBe(4), { timeout: 3000 });
    const footer = await screen.findByTestId("chat-footer", {}, { timeout: 3000 });
    expect(footer.textContent).toMatch(/≈\$0\.01/);
    const reply = screen.getAllByTestId("msg-assistant").map((m) => m.textContent).join(" ");
    expect(reply).toContain("Done: I added a 3-second Welcome title");
    expect(screen.getByTestId("lane-Text").textContent).toContain("Welcome");
    // seek_viewer moved the viewer to 1.5 s.
    await waitFor(() => expect(screen.getByTestId("timecode").textContent).toBe("00:00:01:15"));
    expect(screen.queryByTestId("stop")).toBeNull();
    // The conversation is in the history menu.
    fireEvent.click(screen.getByTestId("chat-history-button"));
    expect(screen.getByTestId("chat-history-menu").textContent).toContain("Add an opening title");
  });

  it("reviews a finished turn: what changed, highlighted on the timeline, undone in one step", async () => {
    const composer = await openBlankProject();
    type(composer, "Add an opening title");
    const review = await screen.findByTestId("turn-review", {}, { timeout: 3000 });
    expect(review.textContent).toContain("Changed 1 item");
    // Cost and tokens of the turn, and running totals in the header.
    expect((await screen.findByTestId("turn-usage")).textContent).toMatch(/5\.4k in · 320 out · ≈\$0\.01/);
    await waitFor(() => expect(screen.getByTestId("chat-usage").textContent).toMatch(/This chat: 5\.4k in · 320 out · ≈\$0\.01/));
    const reviewed = () => screen.queryAllByTestId("clip").filter((c) => c.classList.contains("reviewed"));
    expect(reviewed().length).toBe(0);
    fireEvent.click(screen.getByTestId("turn-show"));
    await waitFor(() => expect(reviewed().length).toBe(1));
    expect(reviewed()[0].textContent).toContain("Welcome");
    fireEvent.click(screen.getByTestId("turn-show"));
    await waitFor(() => expect(reviewed().length).toBe(0));
    fireEvent.click(screen.getByTestId("turn-undo"));
    await waitFor(() => expect(screen.getByTestId("lane-Text").textContent).not.toContain("Welcome"));
    await waitFor(() => expect(screen.getByTestId("turn-review").textContent).toContain("Undone"));
    expect(screen.queryByTestId("turn-undo")).toBeNull();
    // Undoing the turn is itself one undo step.
    expect(screen.getByTestId("undo").hasAttribute("disabled")).toBe(false);
  });

  it("checks a new key with a real request and says why it failed", async () => {
    window.__oveMock!.agent.hasKey = false;
    window.__oveMock!.agent.keyWorks = false;
    render(<App />);
    fireEvent.click(screen.getByTestId("home-blank"));
    await screen.findByTestId("editor");
    fireEvent.click(screen.getByTestId("toggle-chat"));
    const card = await screen.findByTestId("key-card");
    expect(screen.getByTestId("assistant-data").textContent).toContain("Never sent: your media files themselves");
    fireEvent.change(screen.getByTestId("key-input"), { target: { value: "sk-ant-test-0123456789" } });
    fireEvent.click(screen.getByTestId("key-save"));
    expect((await screen.findByTestId("key-error")).textContent).toContain("rejected");
    expect(card.isConnected).toBe(true);
    // A working key gets a plain confirmation before the first message.
    window.__oveMock!.agent.keyWorks = true;
    fireEvent.change(screen.getByTestId("key-input"), { target: { value: "sk-ant-test-0123456789" } });
    fireEvent.click(screen.getByTestId("key-save"));
    expect((await screen.findByTestId("key-check")).textContent).toContain("Key works");
  });

  it("Shift+Enter keeps typing instead of sending", async () => {
    const composer = await openBlankProject();
    fireEvent.change(composer, { target: { value: "line one" } });
    fireEvent.keyDown(composer, { key: "Enter", shiftKey: true });
    expect(screen.queryByTestId("msg-user")).toBeNull();
  });

  it("stops a running turn", async () => {
    window.__oveMock!.agent.stepMs = 40;
    const composer = await openBlankProject();
    type(composer, "Make a teaser");
    fireEvent.click(await screen.findByTestId("stop"));
    const footer = await screen.findByTestId("chat-footer", {}, { timeout: 3000 });
    expect(footer.textContent).toBe("Stopped.");
    expect(screen.getByTestId("lane-Text").textContent).not.toContain("Welcome");
    expect(await screen.findByTestId("send")).toBeTruthy();
  });

  it("stays closed without a key until opened, then asks for a key and validates it", async () => {
    window.__oveMock!.agent.hasKey = false;
    render(<App />);
    fireEvent.click(screen.getByTestId("home-blank"));
    await screen.findByTestId("editor");
    // Not pushed on people who haven't set the assistant up; the toggle stays available.
    await act(() => new Promise((r) => setTimeout(r, 50)));
    expect(screen.queryByTestId("chat")).toBeNull();
    fireEvent.click(screen.getByTestId("toggle-chat"));
    const input = await screen.findByTestId("key-input");
    expect(screen.getByTestId("key-card").textContent).toContain("your own Anthropic API key");
    expect(screen.getByTestId<HTMLButtonElement>("send").disabled).toBe(true);
    fireEvent.change(input, { target: { value: "not-a-key" } });
    fireEvent.click(screen.getByTestId("key-save"));
    expect(await screen.findByText(/start with sk-ant-/)).toBeTruthy();
    fireEvent.change(input, { target: { value: "sk-ant-test-0123456789" } });
    fireEvent.click(screen.getByTestId("key-save"));
    await waitFor(() => expect(screen.queryByTestId("key-card")).toBeNull());
  });

  it("remembers whether the person opened or closed the assistant", async () => {
    window.__oveMock!.agent.hasKey = false;
    const { unmount } = render(<App />);
    fireEvent.click(screen.getByTestId("home-blank"));
    await screen.findByTestId("editor");
    fireEvent.click(screen.getByTestId("toggle-chat"));
    await screen.findByTestId("key-card");
    unmount();

    // Next launch: opened last time, so it opens again even without a key.
    const second = render(<App />);
    fireEvent.click(screen.getByTestId("home-blank"));
    await screen.findByTestId("editor");
    expect(screen.getByTestId("chat")).toBeTruthy();
    fireEvent.click(screen.getByTestId("close-chat"));
    second.unmount();

    // Closed by the person: stays closed, even with a key.
    window.__oveMock!.agent.hasKey = true;
    render(<App />);
    fireEvent.click(screen.getByTestId("home-blank"));
    await screen.findByTestId("editor");
    await act(() => new Promise((r) => setTimeout(r, 50)));
    expect(screen.queryByTestId("chat")).toBeNull();
  });

  it("shows a question card and continues with the answer", async () => {
    window.__oveMock!.agent.ask = true;
    const composer = await openBlankProject();
    type(composer, "Add a title");
    const card = await screen.findByTestId("question-card", {}, { timeout: 3000 });
    expect(card.textContent).toContain("Which style should the title use?");
    await act(async () => fireEvent.click(screen.getByText("Minimal")));
    await screen.findByTestId("chat-footer", {}, { timeout: 3000 });
    expect(screen.getByTestId("question-card").textContent).toContain("→ Minimal");
    expect(screen.getByTestId("lane-Text").textContent).toContain("Welcome");
  });

  it("sends the Home prompt as the first message of a new project", async () => {
    render(<App />);
    const prompt = screen.getByTestId("home-prompt");
    fireEvent.change(prompt, { target: { value: "A travel diary from Lisbon" } });
    fireEvent.click(screen.getByTestId("home-send"));
    await screen.findByTestId("editor");
    await screen.findByTestId("chat-footer", {}, { timeout: 3000 });
    expect(screen.getByTestId("msg-user").textContent).toBe("A travel diary from Lisbon");
    expect(screen.getByTestId("project-name").textContent).toContain("A travel diary from Lisbon");
  });

  it("asks before an integration's tool runs, shows what it sends, and offers Don't ask only when reviewed", async () => {
    window.__oveMock!.agent.integrationAsk = { reviewed: true, everyCall: false };
    type(await openBlankProject(), "Find rain sounds");
    const card = await screen.findByTestId("integration-ask", {}, { timeout: 3000 });
    expect(card.textContent).toContain("Wikimedia Commons wants to use search_media");
    expect(card.textContent).toContain("commons.wikimedia.org");
    expect(screen.getByTestId("integration-ask-arguments").textContent).toContain('"query": "rain"');
    expect(screen.queryByTestId("integration-ask-unreviewed")).toBeNull();
    // An integration left out of the chat says why.
    expect(screen.getAllByText(/Freesound is not in this chat/).length).toBe(1);
    // The tool has not run before the answer.
    expect(screen.queryByText("Wikimedia Commons: search_media")).toBeNull();
    fireEvent.click(screen.getByRole("checkbox"));
    fireEvent.click(screen.getByRole("button", { name: "Allow" }));
    expect((await screen.findByTestId("integration-ask-answer")).textContent).toBe("Allowed");
    expect(await screen.findByText("Wikimedia Commons: search_media", {}, { timeout: 3000 })).toBeTruthy();
    expect(window.__oveMock!.agent.integrationAnswers).toEqual(["ask-1:true:true"]);
    // The turn finishes before the next test starts one.
    await screen.findByTestId("turn-usage", {}, { timeout: 3000 });
  });

  it("an unreviewed or ask-every-time tool offers no Don't ask; Refuse keeps it from running", async () => {
    window.__oveMock!.agent.integrationAsk = { reviewed: false, everyCall: true };
    type(await openBlankProject(), "Find rain sounds");
    const card = await screen.findByTestId("integration-ask", {}, { timeout: 3000 });
    expect(screen.getByTestId("integration-ask-unreviewed")).toBeTruthy();
    expect(card.textContent).toContain("asks every time");
    expect(screen.queryByRole("checkbox")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Refuse" }));
    expect((await screen.findByTestId("integration-ask-answer")).textContent).toBe("Refused");
    await screen.findByTestId("turn-usage", {}, { timeout: 3000 });
    expect(screen.queryByText("Wikimedia Commons: search_media")).toBeNull();
    expect(window.__oveMock!.agent.integrationAnswers).toEqual(["ask-1:false:false"]);
  });
});

describe("MarkdownLite", () => {
  it("renders paragraphs, lists, bold and code", () => {
    const { container } = render(<MarkdownLite text={"Plan:\n- cut **intro**\n- trim `i3`\n\n1. one\n2. two"} />);
    expect(container.querySelectorAll("ul li").length).toBe(2);
    expect(container.querySelectorAll("ol li").length).toBe(2);
    expect(container.querySelector("strong")?.textContent).toBe("intro");
    expect(container.querySelector("code")?.textContent).toBe("i3");
  });
});
