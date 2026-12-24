// An assistant that takes long to start: the line says where to look, and not before.
import { act, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { SLOW_START_MS, StartingLine } from "./StartingLine";

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

it("says where to look when a start takes long", () => {
  render(<StartingLine message="Starting Codex…" />);
  act(() => {
    vi.advanceTimersByTime(SLOW_START_MS - 1);
  });
  expect(screen.queryByTestId("chat-starting-slow")).toBeNull();
  act(() => {
    vi.advanceTimersByTime(1);
  });
  expect(screen.getByTestId("chat-starting").textContent).toContain("Starting Codex…");
  expect(screen.getByTestId("chat-starting-slow").textContent).toContain("permission");
});
