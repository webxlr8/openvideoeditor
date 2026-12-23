// Robustness: double submissions, repeated failures and switching projects (the alpha robustness pass).
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { commands } from "./bridge";

/** Makes a command answer only after `ms`, like a native command on a busy disk. */
function slow<K extends keyof typeof commands>(name: K, ms = 50) {
  const real = commands[name] as (...a: unknown[]) => Promise<unknown>;
  return vi.spyOn(commands, name).mockImplementation(((...a: unknown[]) =>
    new Promise((r) => setTimeout(() => r(real(...a)), ms))) as never);
}

afterEach(() => vi.restoreAllMocks());

// The whole app renders in each test; under load that takes seconds.
vi.setConfig({ testTimeout: 90_000 });

describe("double submissions", () => {
  it("makes one sample project when Try the sample is clicked twice", async () => {
    const spy = slow("createSampleProject");
    render(<App />);
    fireEvent.click(screen.getByTestId("home-sample"));
    fireEvent.click(screen.getByTestId("home-sample"));
    await screen.findByTestId("editor", {}, { timeout: 15_000 });
    await new Promise((r) => setTimeout(r, 100));
    expect(spy).toHaveBeenCalledTimes(1);
  });

  it("makes one blank project when Blank project is clicked twice", async () => {
    const spy = slow("createProject");
    render(<App />);
    fireEvent.click(screen.getByTestId("home-blank"));
    fireEvent.click(screen.getByTestId("home-blank"));
    await screen.findByTestId("editor", {}, { timeout: 15_000 });
    await new Promise((r) => setTimeout(r, 100));
    expect(spy).toHaveBeenCalledTimes(1);
  });

  it("makes one project when Open a media file is clicked twice", async () => {
    const spy = slow("createProject");
    render(<App />);
    fireEvent.click(screen.getByTestId("home-open"));
    fireEvent.click(screen.getByTestId("home-open"));
    await screen.findByTestId("editor", {}, { timeout: 15_000 });
    await new Promise((r) => setTimeout(r, 100));
    expect(spy).toHaveBeenCalledTimes(1);
  });

  it("lets the person try again after a failed start", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const spy = vi
      .spyOn(commands, "createSampleProject")
      .mockResolvedValueOnce({ status: "error", error: { code: "io", message: "The disk is full." } });
    render(<App />);
    fireEvent.click(screen.getByTestId("home-sample"));
    await screen.findByText("The disk is full.", {}, { timeout: 15_000 });
    spy.mockRestore();
    fireEvent.click(screen.getByTestId("home-sample"));
    await screen.findByTestId("editor", {}, { timeout: 15_000 });
  });
});

describe("undo and redo with nothing to undo", () => {
  it("does nothing, with no error, when the history is empty", async () => {
    const undo = vi.spyOn(commands, "undo");
    const redo = vi.spyOn(commands, "redo");
    render(<App />);
    fireEvent.click(screen.getByTestId("home-blank"));
    await screen.findByTestId("editor", {}, { timeout: 15_000 });
    for (let i = 0; i < 3; i++) {
      fireEvent.keyDown(window, { key: "z", ctrlKey: true });
      fireEvent.keyDown(window, { key: "z", ctrlKey: true, shiftKey: true });
    }
    await new Promise((r) => setTimeout(r, 100));
    expect(undo).not.toHaveBeenCalled();
    expect(redo).not.toHaveBeenCalled();
    expect(screen.queryByTestId("toast")).toBeNull();
  });
});

describe("export double click", () => {
  afterEach(() => {
    window.__oveMock!.exportHold = false;
  });

  it("queues one export when Export is clicked twice while the save dialog opens", async () => {
    render(<App />);
    fireEvent.click(screen.getByTestId("home-open"));
    await screen.findByTestId("editor", {}, { timeout: 15_000 });
    window.__oveMock!.exportHold = true;
    fireEvent.click(screen.getByTestId("open-export"));
    await screen.findByTestId("export-summary", {}, { timeout: 15_000 });
    const start = screen.getByTestId<HTMLButtonElement>("export-start");
    await waitFor(() => expect(start.disabled).toBe(false), { timeout: 15_000 });
    slow("chooseExportPath");
    const queue = vi.spyOn(commands, "queueExport");
    fireEvent.click(start);
    fireEvent.click(start);
    await waitFor(() => expect(queue).toHaveBeenCalled(), { timeout: 15_000 });
    await new Promise((r) => setTimeout(r, 200));
    expect(queue).toHaveBeenCalledTimes(1);
  });
});

describe("toasts", () => {
  it("shows a repeated error once, and different errors each", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    render(<App />);
    fireEvent.click(screen.getByTestId("home-blank"));
    await screen.findByTestId("editor", {}, { timeout: 15_000 });
    // A routed file the app can't open raises the same error each time.
    for (let i = 0; i < 3; i++) await act(async () => window.__oveMock!.routePaths(["/tmp/notes.txt"]));
    await waitFor(() => expect(screen.getAllByTestId("toast").length).toBe(1));
    await act(async () => window.__oveMock!.routePaths(["/tmp/other.txt"]));
    await waitFor(() => expect(screen.getAllByTestId("toast").length).toBe(2));
    expect(screen.getAllByTestId("toast")[1].textContent).toContain("other.txt");
  });
});
