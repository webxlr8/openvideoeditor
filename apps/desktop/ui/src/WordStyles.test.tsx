import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { WordStyles } from "./WordStyles";

type Call = [{ textSpans: Record<string, unknown>[] }, string];
const calls = (f: ReturnType<typeof vi.fn>) => f.mock.calls as unknown as Call[];

describe("word styles", () => {
  it("styles one word with colour, size and emphasis, one change per edit, and clears it", () => {
    const set = vi.fn();
    const detail = { captionText: "Make it big today", textSpans: [{ from: 3, to: 3, color: "#ff0000" }] };
    const { rerender } = render(<WordStyles detail={detail} set={set} />);
    expect(screen.getByTestId("word-3").classList.contains("styled")).toBe(true);
    fireEvent.click(screen.getByTestId("word-2"));
    fireEvent.change(screen.getByTestId("word-color"), { target: { value: "#ffd84d" } });
    expect(set).toHaveBeenCalledTimes(1);
    expect(calls(set)[0][0]).toEqual({
      textSpans: [
        { from: 2, to: 2, color: "#ffd84d" },
        { from: 3, to: 3, color: "#ff0000" },
      ],
    });
    const after = { ...detail, textSpans: calls(set)[0][0].textSpans };
    rerender(<WordStyles detail={after} set={set} />);
    fireEvent.change(screen.getByTestId("word-scale"), { target: { value: "1.2" } });
    expect(calls(set)[1][0].textSpans[0]).toEqual({ from: 2, to: 2, color: "#ffd84d", scale: 1.2 });
    fireEvent.click(screen.getByTestId("word-emphasis"));
    expect(calls(set)[2][0].textSpans[0]).toEqual({ from: 2, to: 2, color: "#ffd84d", fontWeight: 700 });
    fireEvent.click(screen.getByTestId("word-clear"));
    expect(calls(set)[3][0]).toEqual({ textSpans: [{ from: 3, to: 3, color: "#ff0000" }] });
    expect(set).toHaveBeenCalledTimes(4);
  });

  it("ignores sizes out of range", () => {
    const set = vi.fn();
    render(<WordStyles detail={{ captionText: "one two" }} set={set} />);
    fireEvent.click(screen.getByTestId("word-0"));
    fireEvent.change(screen.getByTestId("word-scale"), { target: { value: "40" } });
    expect(set).not.toHaveBeenCalled();
  });
});
