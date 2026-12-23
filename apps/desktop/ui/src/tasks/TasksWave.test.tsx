// The background tasks popover, found in the UI pass before the alpha.
import { act, configure, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { TaskView_Serialize, TasksView_Serialize } from "../bindings";
import { TasksButton } from "./TasksPopover";

// The app takes its time to answer on a busy machine.
configure({ asyncUtilTimeout: 10_000 });

const mock = () => window.__oveMock!;

function task(id: number, over: Partial<TaskView_Serialize> = {}): TaskView_Serialize {
  return {
    id,
    kind: "skim",
    label: `Skim sheet: clip${id}.mov`,
    project: "/lib/Demo.ove",
    priority: "derivative",
    state: "running",
    pauseReason: null,
    progress: null,
    runningAlone: false,
    ...over,
  };
}

function show(view: TasksView_Serialize) {
  act(() => mock().setTasks(view));
}

async function openPopover() {
  fireEvent.click(await screen.findByTestId("tasks-button"));
  return screen.getByTestId("tasks-popover");
}

describe("the background tasks popover", () => {
  it("closes on Escape and gives the focus back to its button", async () => {
    show({ tasks: [], paused: [], runAnyway: [] });
    render(<TasksButton onError={vi.fn()} />);
    show({ tasks: [task(1)], paused: [], runAnyway: [] });
    await openPopover();
    screen.getByTestId("task-cancel-1").focus();
    fireEvent.keyDown(document.activeElement!, { key: "Escape" });
    expect(screen.queryByTestId("tasks-popover")).toBeNull();
    expect(document.activeElement).toBe(screen.getByTestId("tasks-button"));
  });

  it("closes on a click outside it, and stays open on a click inside", async () => {
    show({ tasks: [], paused: [], runAnyway: [] });
    render(<TasksButton onError={vi.fn()} />);
    show({ tasks: [task(2)], paused: [], runAnyway: [] });
    const popover = await openPopover();
    fireEvent.mouseDown(popover);
    expect(screen.getByTestId("tasks-popover")).toBeTruthy();
    fireEvent.mouseDown(document.body);
    expect(screen.queryByTestId("tasks-popover")).toBeNull();
  });

  it("says why work is paused or runs anyway in words, not the reason's code", async () => {
    show({ tasks: [], paused: [], runAnyway: [] });
    render(<TasksButton onError={vi.fn()} />);
    show({
      tasks: [task(3, { state: "paused", pauseReason: "lowPower" })],
      paused: [{ reason: "lowPower", label: "low-power mode" }],
      runAnyway: ["thermal"],
    });
    await openPopover();
    expect(screen.getByTestId("tasks-reason-lowPower").textContent).toContain("Paused: low-power mode");
    expect(screen.getByTestId("task-state-3").textContent).toBe("Paused: low-power mode");
    expect(screen.getByTestId("tasks-overridden-thermal").textContent).toContain("Running anyway (computer is hot)");
  });

  it("shows a long task name in full in its tooltip", async () => {
    const label = "Transcribing Interview with the founder of a very long named company — take 3 (final).mov";
    show({ tasks: [], paused: [], runAnyway: [] });
    render(<TasksButton onError={vi.fn()} />);
    show({ tasks: [task(4, { label })], paused: [], runAnyway: [] });
    const popover = await openPopover();
    expect(popover.querySelector(".bt-label")?.getAttribute("title")).toBe(label);
  });

  it("does not open by itself when new work comes after the last task finished with it open", async () => {
    show({ tasks: [], paused: [], runAnyway: [] });
    render(<TasksButton onError={vi.fn()} />);
    show({ tasks: [task(5)], paused: [], runAnyway: [] });
    await openPopover();
    show({ tasks: [], paused: [], runAnyway: [] });
    expect(screen.queryByTestId("tasks-button")).toBeNull();
    show({ tasks: [task(6)], paused: [], runAnyway: [] });
    expect(await screen.findByTestId("tasks-button")).toBeTruthy();
    expect(screen.queryByTestId("tasks-popover")).toBeNull();
    expect(screen.getByTestId("tasks-button").getAttribute("aria-expanded")).toBe("false");
  });

  it("is drawn over the page under its button, inside the window, not inside the bar that holds the button", async () => {
    show({ tasks: [], paused: [], runAnyway: [] });
    const { container } = render(
      <div style={{ overflow: "hidden" }} data-testid="bar">
        <TasksButton onError={vi.fn()} />
      </div>,
    );
    show({ tasks: [task(7)], paused: [], runAnyway: [] });
    const button = await screen.findByTestId("tasks-button");
    // The button near the window's left edge: a popover lined up with its right edge would start off screen.
    button.getBoundingClientRect = () => ({ left: 20, right: 140, top: 10, bottom: 40, width: 120, height: 30, x: 20, y: 10, toJSON: () => ({}) });
    const popover = await openPopover();
    expect(container.contains(popover)).toBe(false);
    expect(popover.style.top).toBe("46px");
    expect(Number.parseFloat(popover.style.left)).toBeGreaterThanOrEqual(8);
  });
});
