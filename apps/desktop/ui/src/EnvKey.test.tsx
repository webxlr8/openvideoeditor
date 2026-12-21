// A key from the ANTHROPIC_API_KEY environment variable cannot be removed in the app (removing clears the credential
// store only): Settings → API keys offers no Remove for it and says where it comes from instead.
import { render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { Settings } from "./Settings";

afterEach(() => {
  window.__oveMock!.agent.keyFromEnv = false;
  window.__oveMock!.agent.hasKey = true;
});

describe("an API key from the environment", () => {
  it("has no Remove button and names its environment variable", async () => {
    window.__oveMock!.agent.hasKey = true;
    window.__oveMock!.agent.keyFromEnv = true;
    render(<Settings onError={() => {}} initialSection="keys" />);
    const anthropic = await screen.findByTestId("key-anthropic");
    expect(await screen.findByTestId("agent-key-env")).toBeTruthy();
    expect(screen.getByTestId("agent-key-env").textContent).toContain("ANTHROPIC_API_KEY");
    expect(within(anthropic).queryByRole("button", { name: "Remove" })).toBeNull();
  });

  it("keeps Remove for a key saved in the credential store", async () => {
    window.__oveMock!.agent.hasKey = true;
    window.__oveMock!.agent.keyFromEnv = false;
    render(<Settings onError={() => {}} initialSection="keys" />);
    const anthropic = await screen.findByTestId("key-anthropic");
    expect(await within(anthropic).findByRole("button", { name: "Remove" })).toBeTruthy();
    expect(screen.queryByTestId("agent-key-env")).toBeNull();
  });
});
