// A Claude sign-in another app keeps: the chat's sign-in card offers it, one click uses it, and Settings goes back.
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";

import { getPreferences, initPreferences } from "../prefs/store";
import { ClaudeSignInNote } from "./ClaudeSignInNote";
import { SignInCard, useAgentSignIn } from "./SignInCard";

const mock = () => window.__oveMock!;
const DIR = "/Users/me/orca/claude-profiles/one/home";

function Chat({ agent }: { agent: string }) {
  const signedIn = useAgentSignIn(agent);
  return signedIn === false ? (
    <SignInCard agent={agent} name={agent} onError={(e) => expect(e).toBeNull()} />
  ) : (
    <p data-testid="answer">{String(signedIn)}</p>
  );
}

beforeEach(async () => {
  await initPreferences();
  act(() => mock().otherWindowPrefs({ claudeProfile: "" }));
  mock().agent.signedIn = false;
  mock().agent.claudeSignIns = [{ dir: DIR, app: "Orca" }];
});

describe("a Claude sign-in another app keeps", () => {
  it("is offered on the card and used with one click", async () => {
    render(<Chat agent="claude" />);
    const use = await screen.findByTestId("chat-sign-in-other");
    expect(use.textContent).toBe("Use the Claude sign-in from Orca");
    fireEvent.click(use);
    await waitFor(() => expect(screen.getByTestId("answer").textContent).toBe("true"));
    expect(mock().preferences.claudeProfile).toBe(DIR);
  });

  it("is not offered to other assistants, nor when there is none", async () => {
    const { unmount } = render(<Chat agent="codex" />);
    await screen.findByTestId("chat-sign-in-first");
    expect(screen.queryByTestId("chat-sign-in-other")).toBeNull();
    unmount();
    mock().agent.claudeSignIns = [];
    render(<Chat agent="claude" />);
    await screen.findByTestId("chat-sign-in-first");
    expect(screen.queryByTestId("chat-sign-in-other")).toBeNull();
  });

  it("can be given up in Settings", async () => {
    render(<ClaudeSignInNote />);
    act(() => mock().otherWindowPrefs({ claudeProfile: DIR }));
    fireEvent.click(await screen.findByTestId("claude-sign-in-own"));
    await waitFor(() => expect(screen.queryByTestId("claude-sign-in-note")).toBeNull());
    await waitFor(() => expect(mock().preferences.claudeProfile).toBeNull());
    expect(getPreferences().claudeProfile).toBeNull();
  });
});
