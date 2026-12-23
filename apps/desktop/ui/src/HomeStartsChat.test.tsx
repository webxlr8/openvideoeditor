// A turn started from Home (a prompt or a template): on a slow computer the message was sent before the chat had
// subscribed to the assistant's events, and the conversation stayed empty.
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { commands, events } from "./bridge";
import { setChatListening, whenChatListens } from "./chat/listening";

afterEach(() => {
  vi.restoreAllMocks();
  vi.useRealTimers();
});

describe("a turn started from Home", { timeout: 60_000 }, () => {
  it("is sent once the chat listens, so its message shows", async () => {
    await commands.agentSetKey("placeholder-for-this-test");
    const listen = events.agentUiEvent.listen.bind(events.agentUiEvent);
    let subscribe = () => {};
    const slow = new Promise<void>((go) => (subscribe = go));
    const listening = vi.spyOn(events.agentUiEvent, "listen").mockImplementation(async (cb) => {
      await slow;
      return listen(cb);
    });
    const send = vi.spyOn(commands, "agentSend");
    render(<App />);
    fireEvent.change(screen.getByTestId("home-prompt"), { target: { value: "Cut the pauses" } });
    fireEvent.keyDown(screen.getByTestId("home-prompt"), { key: "Enter" });
    await screen.findByTestId("chat", {}, { timeout: 20_000 });
    await waitFor(() => expect(listening).toHaveBeenCalled());
    await act(() => new Promise((r) => setTimeout(r, 200)));
    expect(send).not.toHaveBeenCalled();
    await act(async () => subscribe());
    expect((await screen.findByTestId("msg-user", {}, { timeout: 10_000 })).textContent).toContain("Cut the pauses");
    expect(send).toHaveBeenCalledTimes(1);
  });

  it("is sent anyway when no chat opens in time", async () => {
    setChatListening(false);
    vi.useFakeTimers();
    const sent = vi.fn();
    const waited = whenChatListens(1000).then(sent);
    await vi.advanceTimersByTimeAsync(999);
    expect(sent).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    await waited;
    expect(sent).toHaveBeenCalledTimes(1);
  });
});
