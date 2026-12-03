// AI generation actions in the window (the app mounts the AI action card) (extend-ai-generation-actions task 4.3), against the browser mock: the Generate
// panel offers only the inputs a model takes, the AI section says why an action is not available, the AI action card
// prices an action and needs confirmation (over budget too), and the project budget is saved. Placement, budgets and
// providers are tested natively (crates/ove-generate/tests/actions.rs, ledger.rs; crates/ove-cli/tests/mcp_actions.rs).

import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "../App";
import { commands } from "../bridge";
import { GenerationSpend } from "../settings/GenerationSpend";
import { AiSection } from "./AiSection";
import { askAiAction, loadClipActions } from "./aiActions";

async function openProject() {
  render(<App />);
  fireEvent.click(screen.getByTestId("home-open"));
  await screen.findByTestId("editor");
}

/** A video clip and an image clip on the first video track. Returns their ids. */
async function addClips() {
  const v = await commands.projectView();
  if (v.status !== "ok" || !v.data) throw new Error("no project");
  const track = v.data.tracks.find((t) => t.kind === "video")!;
  await commands.addItems(
    JSON.stringify([
      {
        trackId: track.id,
        type: "video",
        startTime: 0,
        endTime: 4,
        name: "Shot",
      },
      {
        trackId: track.id,
        type: "image",
        startTime: 4,
        endTime: 7,
        name: "Still",
      },
    ]),
    null,
  );
  const after = await commands.projectView();
  if (after.status !== "ok" || !after.data) throw new Error("no project");
  const items = after.data.items;
  const id = (name: string) =>
    items.find((i) => i.name === name)!.id;
  return { video: id("Shot"), image: id("Still") };
}

describe("AI generation actions (4.3)", () => {
  it("the Generate panel hides inputs the model does not take", async () => {
    await openProject();
    fireEvent.click(screen.getByTestId("rail-generate"));
    await screen.findByTestId("generate-panel");
    fireEvent.click(screen.getByTestId("gen-kind-video"));
    const model = await screen.findByTestId<HTMLSelectElement>("gen-model");
    const ids = [...model.options].map((o) => o.value);
    expect(ids).toContain("fal:kling-2.1");
    expect(ids).not.toContain("fal:topaz-upscale");
    // Kling 2.1 takes a first frame but no last frame.
    expect(screen.getByTestId("gen-first-frame")).toBeTruthy();
    expect(screen.queryByTestId("gen-last-frame")).toBeNull();
    expect(screen.queryByTestId("gen-add-ref")).toBeNull();
    // The first-and-last-frame model offers the last frame.
    fireEvent.change(model, { target: { value: "fal:kling-2.1-pro" } });
    expect(await screen.findByTestId("gen-last-frame")).toBeTruthy();
    // The reference model takes images, addressed as @Image1… with the mention picker.
    fireEvent.change(model, { target: { value: "fal:vidu-q1-references" } });
    expect(await screen.findByTestId("gen-add-ref")).toBeTruthy();
    expect(screen.queryByTestId("gen-first-frame")).toBeNull();
  });

  it("the AI section explains why an action is not available", async () => {
    await openProject();
    const { video, image } = await addClips();
    render(<AiSection itemId={image} itemName="Still" rev={0} audio={[]} />);
    const lip =
      await screen.findByTestId<HTMLButtonElement>("ai-action-lipsync");
    expect(lip.disabled).toBe(true);
    expect(screen.getByTestId("ai-reason-lipsync").textContent).toBe(
      "needs a video clip",
    );
    const onVideo = await loadClipActions(video);
    expect(onVideo.find((a) => a.kind === "upscale")?.available).toBe(true);
    expect(onVideo.find((a) => a.kind === "rerun")?.reason).toBe(
      "the clip was not generated",
    );
  });

  it("the action card shows the estimate and the price date, and spends only on confirmation", async () => {
    await openProject();
    const { video } = await addClips();
    await commands.setProviderKey("fal", "fal-key-0123456789abcdef");
    const actions = await loadClipActions(video);
    askAiAction({
      itemId: video,
      itemName: "Shot",
      action: actions.find((a) => a.kind === "upscale")!,
      audio: [],
    });
    const est = await screen.findByTestId("ai-estimate");
    expect(est.textContent).toContain("$0.32");
    expect(est.textContent).toContain("2026-12-03");
    expect(screen.getByTestId("ai-upload-note").textContent).toContain(
      "uploaded",
    );
    expect(screen.queryByTestId("ai-over-budget")).toBeNull();
    fireEvent.click(screen.getByTestId("ai-replace"));
    fireEvent.click(screen.getByTestId("ai-start"));
    expect(screen.getByTestId("ai-start").textContent).toContain(
      "Confirm: spend",
    );
    expect(
      window.__oveMock!.calls.some((c) => c.startsWith("startAction")),
    ).toBe(false);
    fireEvent.click(screen.getByTestId("ai-start"));
    await waitFor(() =>
      expect(window.__oveMock!.calls).toContain(
        `startAction:upscale:${video}:replace`,
      ),
    );
  });

  it("over the project budget, the card says so and asks to spend anyway; the budget is saved", async () => {
    await openProject();
    const { video } = await addClips();
    render(
      <GenerationSpend
        onError={(e) => {
          throw new Error(e.message);
        }}
      />,
    );
    fireEvent.change(await screen.findByTestId("project-budget"), {
      target: { value: "0.10" },
    });
    fireEvent.click(screen.getByTestId("project-budget-save"));
    await waitFor(() =>
      expect(window.__oveMock!.calls).toContain("setProjectBudget:0.1"),
    );
    const actions = await loadClipActions(video);
    askAiAction({
      itemId: video,
      itemName: "Shot",
      action: actions.find((a) => a.kind === "upscale")!,
      audio: [],
    });
    expect((await screen.findByTestId("ai-over-budget")).textContent).toContain(
      "budget of $0.10",
    );
    fireEvent.click(screen.getByTestId("ai-start"));
    expect(screen.getByTestId("ai-start").textContent).toContain(
      "Spend anyway",
    );
    window.__oveMock!.projectBudget = null;
  });
});
