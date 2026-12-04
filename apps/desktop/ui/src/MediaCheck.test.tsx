import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "./App";

const checks = () => window.__oveMock!.calls.filter((c) => c === "checkMediaFiles").length;

describe("media files are checked again when the person comes back", () => {
  it("the page getting the focus or becoming visible asks for a media check while a project is open", async () => {
    render(<App />);
    fireEvent.click(screen.getByTestId("home-open"));
    await screen.findByTestId("editor");
    const before = checks();
    window.dispatchEvent(new Event("focus"));
    expect(checks()).toBe(before + 1);
    document.dispatchEvent(new Event("visibilitychange"));
    expect(checks()).toBe(before + 2);
  });
});
