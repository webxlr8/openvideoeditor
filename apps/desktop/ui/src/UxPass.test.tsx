// Fixes from the UX pass before release: each test is one thing a person saw go wrong in the mock-bridge UI.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { App } from "./App";
import type { AgentInfo } from "./bindings";
import { ExportDialog } from "./ExportDialog";
import { AssistantPicker } from "./agents/AssistantPicker";

const noop = () => undefined;

async function openDialog(duration?: number) {
  render(<ExportDialog projectName="Sample" duration={duration} onClose={noop} onError={noop} />);
  const dialog = await screen.findByTestId("export-dialog");
  await within(dialog).findByTestId("export-presets");
  return dialog;
}

describe("export dialog", () => {
  afterEach(() => {
    window.__oveMock!.exportHold = false;
  });

  it("starts a part of the timeline as the whole timeline, not as an empty 0–0 range", async () => {
    await openDialog(12.5);
    fireEvent.click(screen.getByTestId("export-range-part"));
    expect(screen.getByTestId<HTMLInputElement>("export-range-start").value).toBe("0");
    expect(screen.getByTestId<HTMLInputElement>("export-range-end").value).toBe("12.5");
  });

  it("says the export is starting when no other export is ahead of it", async () => {
    window.__oveMock!.exportHold = true;
    render(<App />);
    fireEvent.click(screen.getByTestId("home-open"));
    fireEvent.click(await screen.findByTestId("open-export"));
    await within(await screen.findByTestId("export-dialog")).findByTestId("export-presets");
    await waitFor(() => expect(screen.getByTestId("export-summary").textContent).toBeTruthy());
    fireEvent.click(screen.getByTestId("export-start"));
    const progress = await screen.findByTestId("export-progress");
    expect(progress.getAttribute("data-status")).toBe("queued");
    expect(progress.textContent).toContain("Starting…");
    expect(progress.textContent).not.toContain("0 earlier");
  });
});

describe("editor", () => {
  async function openEditor() {
    render(<App />);
    fireEvent.click(screen.getByTestId("home-open"));
    await screen.findByTestId("editor");
    await waitFor(() => expect(screen.getAllByTestId("clip").length).toBeGreaterThan(0));
  }

  it("points a new, empty timeline at the project's media instead of asking for an import", async () => {
    await openEditor();
    fireEvent.click(screen.getByTestId("timeline-new"));
    const empty = await screen.findByTestId("timeline-empty");
    expect(empty.textContent).toBe("Drag clips here from the Media panel to start this timeline.");
  });

  it("names the chat's conversation list button", async () => {
    await openEditor();
    const button = await screen.findByTestId("chat-history-button");
    expect(button.getAttribute("aria-label")).toBe("Conversations");
  });
});

describe("assistant picker", () => {
  const agent = (id: string, state: AgentInfo["state"]): AgentInfo => ({
    id,
    name: id,
    vendor: "Vendor",
    state,
    version: null,
    getIt: "https://example.com",
    connectRuns: false,
    connectInstructions: "",
  });

  it("lists the choices that can be picked before the assistants that are not installed", () => {
    render(
      <AssistantPicker value={null} onChange={noop} agents={[agent("grok", "notInstalled"), agent("claude", "ready")]} />,
    );
    expect(screen.getAllByRole("radio").map((r) => r.getAttribute("data-testid"))).toEqual([
      "assistant-claude",
      "assistant-api-key",
      "assistant-none",
      "assistant-grok",
    ]);
  });
});
