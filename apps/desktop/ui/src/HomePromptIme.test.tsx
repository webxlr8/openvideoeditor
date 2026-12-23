// Home's prompt: Enter that confirms a word typed with an input method (Japanese, Chinese, Korean) only confirms the
// word. Found in the alpha UI pass: that Enter started the project with a half-typed description.
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { Home } from "./Home";

describe("Home's prompt and input methods", { timeout: 30_000 }, () => {
  it("does not start a project on the Enter that ends a composition", () => {
    const onPrompt = vi.fn();
    render(<Home projects={[]} onOpenFile={vi.fn()} onBlank={vi.fn()} onOpenProject={vi.fn()} onPrompt={onPrompt} />);
    const prompt = screen.getByTestId("home-prompt");
    fireEvent.change(prompt, { target: { value: "旅行の動画" } });
    fireEvent.keyDown(prompt, { key: "Enter", isComposing: true });
    expect(onPrompt).not.toHaveBeenCalled();
    fireEvent.keyDown(prompt, { key: "Enter" });
    expect(onPrompt).toHaveBeenCalledWith("旅行の動画");
  });
});
