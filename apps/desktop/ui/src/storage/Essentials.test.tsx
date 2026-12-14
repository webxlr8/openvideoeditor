// The essentials card: one step downloads the models the everyday features need; "Not now" keeps it off Home; it
// disappears once they are there, and Settings → Storage always shows it.
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { App } from "../App";

afterEach(() => localStorage.clear());

describe("essentials", () => {
  it("downloads the recommended models in one step from Home, and then leaves", async () => {
    window.__oveMock!.captions = { installed: [], stepMs: 1 };
    window.__oveMock!.runtime = { installed: false, stepMs: 1 };
    window.__oveMock!.localAgents = ["claude"];
    render(<App />);
    const card = await screen.findByTestId("essentials");
    expect(screen.getByTestId("essentials-speech").textContent).toContain("Speech to text");
    // The larger speech model is offered but not ticked.
    const accurate = screen.getByTestId("essentials-accurate").querySelector("input")!;
    expect(accurate.checked).toBe(false);
    fireEvent.click(screen.getByTestId("essentials-download"));
    await waitFor(() => {
      const calls = window.__oveMock!.calls;
      expect(calls).toContain("installLocalModel:whisper-base");
      expect(calls).toContain("installLocalModel:onnxruntime");
    });
    expect(window.__oveMock!.calls).not.toContain("installLocalModel:whisper-small");
    // The installed agent's chat connector is prepared in the same step.
    await waitFor(() => expect(window.__oveMock!.calls).toContain("prepareAgent:claude"));
    await waitFor(() => expect(card.isConnected).toBe(false));
  });

  it("stays off Home after Not now, and Settings still offers it", async () => {
    window.__oveMock!.captions = { installed: [], stepMs: 1 };
    window.__oveMock!.runtime = { installed: false, stepMs: 1 };
    const { unmount } = render(<App />);
    fireEvent.click(await screen.findByTestId("essentials-not-now"));
    expect(screen.queryByTestId("essentials")).toBeNull();
    unmount();
    render(<App />);
    await screen.findByTestId("home");
    expect(screen.queryByTestId("essentials")).toBeNull();
    fireEvent.click(screen.getByTestId("nav-settings"));
    fireEvent.click(await screen.findByTestId("set-storage"));
    expect(await screen.findByTestId("essentials")).toBeTruthy();
    expect(screen.queryByTestId("essentials-not-now")).toBeNull();
  });
});
