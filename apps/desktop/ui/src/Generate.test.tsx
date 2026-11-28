import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "./App";
import { commands } from "./bridge";
import { keyToAction, resetBindings } from "./keys";

async function openGenerate() {
  render(<App />);
  fireEvent.click(screen.getByTestId("home-open"));
  await screen.findByTestId("editor");
  fireEvent.click(screen.getByTestId("rail-generate"));
  return screen.findByTestId("generate-panel");
}

describe("generate panel", () => {
  it("asks for a key, shows the estimate, needs confirmation, and fills the placeholder", async () => {
    await openGenerate();
    // No fal.ai key yet: the key entry is shown and Generate is disabled.
    const keyBox = await screen.findByTestId("key-fal");
    fireEvent.change(screen.getByTestId("gen-prompt"), {
      target: { value: "A lighthouse at dawn" },
    });
    await screen.findByTestId("gen-estimate");
    expect(screen.getByTestId("gen-estimate").textContent).toContain("$0.025");
    expect(screen.getByTestId<HTMLButtonElement>("gen-start").disabled).toBe(
      true,
    );
    fireEvent.change(keyBox.querySelector("input")!, {
      target: { value: "fal-key-0123456789abcdef" },
    });
    fireEvent.click(screen.getByText("Save"));
    await waitFor(() => expect(screen.queryByTestId("key-fal")).toBeNull());

    // First click asks to confirm the spend; only the second starts the job.
    fireEvent.click(screen.getByTestId("gen-start"));
    expect(screen.getByTestId("gen-start").textContent).toContain(
      "Confirm: spend",
    );
    expect(
      window.__oveMock!.calls.some((c) => c.startsWith("startGeneration")),
    ).toBe(false);
    fireEvent.click(screen.getByTestId("gen-start"));
    await waitFor(() =>
      expect(window.__oveMock!.calls).toContain("startGeneration:image"),
    );
    await screen.findByTestId("gen-job");
    await waitFor(
      () => expect(screen.getByTestId("gen-job").textContent).toContain("done"),
      { timeout: 3000 },
    );
  });

  it("clones a voice from project media only after consent, and picks it", async () => {
    await openGenerate();
    fireEvent.click(screen.getByTestId("gen-kind-voice"));
    const keyBox = await screen.findByTestId("key-elevenlabs");
    fireEvent.change(keyBox.querySelector("input")!, { target: { value: "el-key-0123456789abcdef" } });
    fireEvent.click(screen.getByText("Save"));
    fireEvent.click(await screen.findByTestId("clone-open"));
    fireEvent.change(screen.getByTestId("clone-name"), { target: { value: "Ana" } });
    expect(screen.getByTestId("clone-length").textContent).toContain("Uses");
    const start = screen.getByTestId<HTMLButtonElement>("clone-start");
    expect(start.disabled).toBe(true);
    fireEvent.change(screen.getByTestId("clone-from"), { target: { value: "55" } });
    expect(screen.getByTestId("clone-length").textContent).toContain("Less than 10 s");
    fireEvent.change(screen.getByTestId("clone-from"), { target: { value: "0" } });
    fireEvent.click(screen.getByTestId("clone-consent"));
    expect(start.disabled).toBe(false);
    fireEvent.click(start);
    expect((await screen.findByTestId("clone-done")).textContent).toContain("“Ana” is ready");
    expect(window.__oveMock!.calls.some((c) => c.startsWith("cloneVoice:Ana:"))).toBe(true);
    expect(screen.getAllByDisplayValue("Ana").some((el) => el.tagName === "SELECT")).toBe(true);
    await commands.clearProviderKey("elevenlabs");
  });

  it("switches kinds with their own options", async () => {
    await openGenerate();
    fireEvent.click(screen.getByTestId("gen-kind-video"));
    expect(screen.getByText("5 s")).toBeTruthy();
    fireEvent.click(screen.getByTestId("gen-kind-voice"));
    expect(screen.getByTestId("key-elevenlabs")).toBeTruthy();
  });
});

describe("settings", () => {
  it("opens from home, stores provider keys and rebinds shortcuts", async () => {
    resetBindings();
    render(<App />);
    fireEvent.click(screen.getByTestId("nav-settings"));
    await screen.findByTestId("settings");
    fireEvent.click(screen.getByTestId("set-keys"));
    const el = await screen.findByTestId("key-elevenlabs");
    fireEvent.change(el.querySelector("input")!, {
      target: { value: "el-key-0123456789abcdef" },
    });
    fireEvent.click(el.querySelector("button")!);
    await waitFor(() =>
      expect(screen.getByTestId("key-elevenlabs").textContent).toContain(
        "key saved",
      ),
    );

    fireEvent.click(screen.getByTestId("set-shortcuts"));
    fireEvent.click(await screen.findByTestId("bind-split"));
    expect(screen.getByTestId("bind-split").textContent).toBe("Press a key…");
    fireEvent.keyDown(window, { key: "x" });
    await waitFor(() =>
      expect(screen.getByTestId("bind-split").textContent).toBe("X"),
    );
    const k = {
      shiftKey: false,
      metaKey: false,
      ctrlKey: false,
      altKey: false,
      target: document.body,
    };
    expect(keyToAction({ ...k, key: "x" })).toEqual({ type: "split" });
    resetBindings();
  });
});

describe("templates", () => {
  it("starts a project from a template with the frame shape and a brief", async () => {
    render(<App />);
    fireEvent.click(screen.getByTestId("nav-templates"));
    await screen.findByTestId("templates-page");
    fireEvent.click(screen.getByTestId("template-podcast-clip"));
    // The show is required: starting without it says so and stays in the dialog.
    fireEvent.click(await screen.findByTestId("template-start"));
    expect(screen.getByTestId("template-missing").textContent).toContain(
      "Show and episode",
    );
    fireEvent.change(screen.getByTestId("template-field-subject"), {
      target: { value: "Harbour Talks, episode 12" },
    });
    fireEvent.click(screen.getByTestId("template-start"));
    await screen.findByTestId("editor");
    await waitFor(() =>
      expect(screen.getByTestId("project-bar").textContent).toContain("9:16"),
    );
    expect(screen.getByTestId("project-bar").textContent).toContain(
      "Podcast clip – Harbour Talks",
    );
  });
});

describe("about and crash reports", () => {
  it("mentions a recorded problem once and checks for updates", async () => {
    window.__oveMock!.crashReports = [
      {
        path: "/logs/crash-reports/crash-1.txt",
        at: 1,
        summary: "index out of bounds",
        seen: false,
      },
    ];
    render(<App />);
    await waitFor(() =>
      expect(
        screen
          .getAllByTestId("toast")
          .some((t) => t.textContent?.includes("ran into a problem")),
      ).toBe(true),
    );
    fireEvent.click(screen.getByTestId("nav-settings"));
    fireEvent.click(await screen.findByTestId("set-about"));
    fireEvent.click(screen.getByTestId("check-updates"));
    await waitFor(() =>
      expect(screen.getByTestId("update-result").textContent).toContain(
        "0.2.0",
      ),
    );
    window.__oveMock!.crashReports = [];
  });
});
