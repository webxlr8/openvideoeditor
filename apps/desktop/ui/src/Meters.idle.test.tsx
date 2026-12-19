import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { Meters } from "./Meters";

describe("meters before anything plays", () => {
  it("hide the loudness numbers instead of showing dashes, and keep their place", () => {
    render(<Meters />);
    const numbers = screen.getByTestId("meter-numbers");
    expect(numbers.className).toContain("meter-numbers-quiet");
    // Still in the layout (hidden, not removed), so the viewer does not move when playback starts.
    expect(screen.getByTestId("meter-tp")).toBeTruthy();
  });
});
