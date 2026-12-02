import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { App } from "./App";
import { commands } from "./bridge";
import { parseCap } from "./Settings";

async function openSettings(section: string) {
  render(<App />);
  fireEvent.click(screen.getByTestId("nav-settings"));
  fireEvent.click(await screen.findByTestId(`set-${section}`));
}

beforeEach(() => {
  window.__oveMock!.agent.hasKey = true;
  window.__oveMock!.agent.keyWorks = true;
});

describe("settings", () => {
  it("puts the command line on the search path and takes it off again", async () => {
    await openSettings("agents");
    expect((await screen.findByTestId("cli-row")).textContent).toContain("does not find ove yet");
    fireEvent.click(screen.getByTestId("cli-install"));
    await waitFor(() => expect(screen.getByTestId("cli-row").textContent).toContain("A new terminal finds ove."));
    expect(screen.getByTestId("cli-install").textContent).toBe("Remove from PATH");
    fireEvent.click(screen.getByTestId("cli-install"));
    await waitFor(() => expect(screen.getByTestId("cli-install").textContent).toBe("Add to PATH"));
    expect(window.__oveMock!.calls).toEqual(expect.arrayContaining(["cliInstall:true", "cliInstall:false"]));
  });

  it("chooses another library folder and goes back to the default", async () => {
    window.__oveMock!.libraryFolderAnswer = "D:/Projects/Video";
    await openSettings("library");
    expect((await screen.findByTestId("library-dir")).textContent).toBe("/mock/library");
    expect(screen.queryByTestId("library-default")).toBeNull();
    fireEvent.click(screen.getByTestId("library-choose"));
    await waitFor(() => expect(screen.getByTestId("library-dir").textContent).toBe("D:/Projects/Video"));
    expect(screen.getByTestId("library-note").textContent).toContain("stay where they are");
    fireEvent.click(screen.getByTestId("library-default"));
    await waitFor(() => expect(screen.getByTestId("library-dir").textContent).toBe("/mock/library"));
    expect(window.__oveMock!.calls).toContain("setLibrary:default");
    window.__oveMock!.libraryFolderAnswer = null;
  });

  it("reads spend caps as dollars, empty meaning no cap", () => {
    expect(parseCap("")).toBeNull();
    expect(parseCap(" $2.50 ")).toBe(2.5);
    expect(parseCap("0")).toBe("invalid");
    expect(parseCap("lots")).toBe("invalid");
  });

  it("edits the assistant's spend caps and turn limits", async () => {
    await openSettings("assistant");
    const turnCap = await screen.findByTestId<HTMLInputElement>("limit-turn-cap");
    expect(turnCap.value).toBe("2.00");
    expect(screen.getByTestId<HTMLInputElement>("limit-month-cap").value).toBe("");
    expect(screen.getByTestId<HTMLInputElement>("limit-requests").value).toBe("30");
    expect(screen.getByTestId<HTMLInputElement>("limit-minutes").value).toBe("15");
    fireEvent.change(screen.getByTestId("limit-month-cap"), { target: { value: "abc" } });
    fireEvent.click(screen.getByTestId("limits-save"));
    expect(screen.getByTestId("assistant-limits").textContent).toContain("must be an amount in dollars");
    fireEvent.change(screen.getByTestId("limit-month-cap"), { target: { value: "25" } });
    fireEvent.change(turnCap, { target: { value: "" } });
    fireEvent.change(screen.getByTestId("limit-requests"), { target: { value: "50" } });
    fireEvent.click(screen.getByTestId("limits-save"));
    await waitFor(() => expect(screen.getByTestId("limits-save").textContent).toBe("Saved"));
    const s = await commands.agentStatus();
    expect(s.status === "ok" && s.data.limits).toEqual({
      turnCapUsd: null,
      projectMonthCapUsd: 25,
      maxRequests: 50,
      maxMinutes: 15,
    });
    // Back to the defaults for the other tests.
    await commands.agentSetLimits({ turnCapUsd: 2, projectMonthCapUsd: null, maxRequests: 30, maxMinutes: 15 });
  });

  it("tests the assistant key and says exactly what is sent", async () => {
    await openSettings("assistant");
    expect((await screen.findByTestId("assistant-data")).textContent).toContain(
      "the timeline as text (item names and times, text and caption words, media file names)",
    );
    // The key itself is on the API keys page.
    fireEvent.click(screen.getByTestId("open-keys"));
    await screen.findByTestId("key-anthropic");
    window.__oveMock!.agent.keyWorks = false;
    fireEvent.click(screen.getByTestId("agent-key-test"));
    expect((await screen.findByTestId("agent-key-check")).textContent).toContain("rejected");
    window.__oveMock!.agent.keyWorks = true;
    fireEvent.click(screen.getByTestId("agent-key-test"));
    await waitFor(() => expect(screen.getByTestId("agent-key-check").textContent).toBe("Key works."));
  });

  it("lists every service's key on one page, with what each is for", async () => {
    await openSettings("keys");
    for (const id of ["anthropic", "fal", "openai", "elevenlabs", "pexels"]) expect(await screen.findByTestId(`key-${id}`)).toBeTruthy();
    expect(screen.getByTestId("key-pexels").textContent).toContain("Free stock photos and video");
    expect(screen.getByTestId("key-elevenlabs").textContent).toContain("voice cloning");
  });

  it("tests a generation key when it is saved, where the provider allows it", async () => {
    await openSettings("generation");
    expect((await screen.findByTestId("generation-data")).textContent).toContain(
      "prompt and any reference image you attach",
    );
    fireEvent.click(screen.getByTestId("open-keys"));
    const box = await screen.findByTestId("key-openai");
    fireEvent.change(box.querySelector("input")!, { target: { value: "sk-openai-test-0123456789" } });
    fireEvent.click(within(box).getByText("Save"));
    await waitFor(() => expect(screen.getByTestId("key-check-openai").textContent).toBe("Key works."));
    expect(screen.getByTestId("key-test-openai")).toBeTruthy();
    // fal.ai has no free request to try a key with: no Test button.
    const fal = screen.getByTestId("key-fal");
    fireEvent.change(fal.querySelector("input")!, { target: { value: "fal-test-key-0123456789" } });
    fireEvent.click(within(fal).getByText("Save"));
    await waitFor(() => expect(within(fal).getByText("key saved")).toBeTruthy());
    expect(screen.queryByTestId("key-test-fal")).toBeNull();
    await commands.clearProviderKey("openai");
    await commands.clearProviderKey("fal");
  });

  it("privacy lists what leaves the computer and nothing vaguer", async () => {
    await openSettings("privacy");
    const list = (await screen.findByTestId("privacy-list")).textContent ?? "";
    expect(list).toContain("still frames of the timeline");
    expect(list).toContain("never sends your media files themselves");
    expect(list).toContain("the provider of an assistant installed on this computer");
    expect(list).toContain("under your own plan with it");
    expect(list).toContain("prompt and any reference image you attach to the provider you pick");
    expect(list).toContain("no telemetry");
    expect(list).toContain("only the words you type to Pexels");
    expect(list).toContain("only after you confirm you may");
  });

  it("turns GPU compositing off and on and shows the active backend", async () => {
    window.__oveMock!.compositing = undefined;
    await openSettings("rendering");
    const box = await screen.findByTestId<HTMLInputElement>("gpu-compositing");
    await waitFor(() => expect(box.disabled).toBe(false));
    expect(box.checked).toBe(true);
    expect(screen.getByTestId("compositing-status").textContent).toBe("Active: GPU (Mock GPU).");
    fireEvent.click(box);
    await waitFor(() =>
      expect(screen.getByTestId("compositing-status").textContent).toBe(
        "Active: CPU — the GPU is turned off in Settings.",
      ),
    );
    expect(box.checked).toBe(false);
    expect(window.__oveMock!.calls).toContain("setGpuCompositing:false");
    fireEvent.click(box);
    await waitFor(() => expect(box.checked).toBe(true));
    window.__oveMock!.compositing = undefined;
  });
});
