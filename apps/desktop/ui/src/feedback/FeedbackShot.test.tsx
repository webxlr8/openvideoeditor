// Send feedback with an optional window screenshot and agents' drafts (add-workspace-modes-and-background-access tasks
// 6.1 and 6.2), against the browser mock. The image work (blur, crop, the saved folder) is tested natively in
// apps/desktop/src-tauri/src/feedback_shot.rs.

import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { FeedbackDialog } from "../Support";

const calls = () => window.__oveMock!.calls;

function dialog() {
  return render(
    <FeedbackDialog
      onClose={() => {}}
      onError={(e) => {
        throw new Error(e.message);
      }}
    />,
  );
}

afterEach(() => {
  vi.restoreAllMocks();
  window.__oveMock!.savedFeedback = undefined;
  window.__oveMock!.feedbackDrafts = [];
});

describe("feedback screenshot (6.1)", () => {
  it("is off by default and a report saves as text only", async () => {
    const fetchSpy = vi.spyOn(globalThis, "fetch");
    const openSpy = vi.spyOn(window, "open").mockImplementation(() => null);
    dialog();
    const toggle = screen.getByTestId<HTMLInputElement>("feedback-shot-toggle");
    expect(toggle.checked).toBe(false);
    fireEvent.change(screen.getByTestId("feedback-text"), { target: { value: "The export froze at 80 %." } });
    await waitFor(() => expect(screen.getByTestId<HTMLButtonElement>("feedback-save").disabled).toBe(false));
    fireEvent.click(screen.getByTestId("feedback-save"));
    await screen.findByTestId("feedback-saved");
    expect(calls()).not.toContain("feedbackCapture");
    expect(calls()).toContain("feedbackSave:text");
    const saved = window.__oveMock!.savedFeedback!;
    expect(saved).toHaveLength(1);
    expect(saved[0].report).toContain("The export froze at 80 %.");
    expect(saved[0].screenshot).toBeNull();
    // No network request and no page opened.
    expect(fetchSpy).not.toHaveBeenCalled();
    expect(openSpy).not.toHaveBeenCalled();
    expect(calls().some((c) => c.startsWith("openUrl"))).toBe(false);
  });

  it("captures the window, blurs the video frame by default, crops, and saves with the screenshot", async () => {
    // The viewer on screen: 400×225 CSS px at (300, 40).
    const viewer = document.createElement("div");
    viewer.setAttribute("data-testid", "viewer-rect");
    viewer.getBoundingClientRect = () => ({ left: 300, top: 40, width: 400, height: 225 }) as DOMRect;
    document.body.appendChild(viewer);
    dialog();
    fireEvent.click(screen.getByTestId("feedback-shot-toggle"));
    const preview = await screen.findByTestId("feedback-shot-preview");
    expect(calls()).toContain("feedbackCapture");
    expect(screen.getByTestId<HTMLInputElement>("feedback-shot-blur").checked).toBe(true);
    expect(calls()).toContain("feedbackPreview:blur");
    // The dialog is drawn again after the capture.
    expect(screen.getByTestId("feedback-dialog").style.visibility).toBe("");

    // Crop by dragging on the preview (the preview is drawn at the window's width here).
    preview.getBoundingClientRect = () => ({ left: 0, top: 0, width: window.innerWidth, height: 400 }) as DOMRect;
    fireEvent.pointerDown(preview, { clientX: 10, clientY: 10 });
    fireEvent.pointerUp(preview, { clientX: 210, clientY: 110 });
    await waitFor(() => expect(calls()).toContain("feedbackPreview:blur:crop"));
    expect(screen.getByTestId("feedback-shot-uncrop")).toBeTruthy();

    fireEvent.click(screen.getByTestId("feedback-save"));
    await screen.findByTestId("feedback-saved");
    const shot = window.__oveMock!.savedFeedback![0].screenshot!;
    expect(shot.blurViewer).toBe(true);
    expect(shot.viewer).toEqual({ x: 300, y: 40, width: 400, height: 225 });
    expect(shot.crop).toEqual({ x: 10, y: 10, width: 200, height: 100 });
    expect(shot.cssWidth).toBe(window.innerWidth);
    viewer.remove();
  });
});

describe("agents' drafts (6.2)", () => {
  it("shows a draft for review and saves nothing until the person acts", async () => {
    window.__oveMock!.feedbackDrafts = [
      {
        id: "fb1",
        createdAt: 0,
        category: "bug",
        severity: "low",
        summary: "apply_timeline lost a caption",
        from: "Claude Code",
        recentTools: ["apply_timeline"],
        lastError: null,
        edited: false,
        report: "Agent report: apply_timeline lost a caption.",
      },
    ];
    const saves = () => calls().filter((c) => c.startsWith("feedbackSave")).length;
    const before = saves();
    dialog();
    const use = await screen.findByTestId("feedback-use-draft-fb1");
    expect(screen.getByTestId("feedback-drafts").textContent).toContain("Claude Code: apply_timeline lost a caption");
    expect(window.__oveMock!.savedFeedback).toBeUndefined();
    fireEvent.click(use);
    expect(screen.getByTestId<HTMLTextAreaElement>("feedback-text").value).toBe(
      "Agent report: apply_timeline lost a caption.",
    );
    expect(window.__oveMock!.savedFeedback).toBeUndefined();
    expect(saves()).toBe(before);
  });
});
