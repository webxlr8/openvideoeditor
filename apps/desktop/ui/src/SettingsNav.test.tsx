// Settings' section list tells assistive technology which section is shown, like Home's sidebar does, and is named
// apart from the sidebar's navigation. Found in the app audit: the active section was only a background colour, and
// the page had two unnamed navigation landmarks.
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "./App";

describe("the Settings section list", () => {
  it("is a named navigation that marks the section shown", async () => {
    render(<App />);
    fireEvent.click(screen.getByTestId("nav-settings"));
    const nav = await screen.findByRole("navigation", { name: "Settings sections" });
    expect(screen.getByTestId("set-library").getAttribute("aria-current")).toBe("page");
    fireEvent.click(screen.getByTestId("set-privacy"));
    expect(screen.getByTestId("set-privacy").getAttribute("aria-current")).toBe("page");
    expect(screen.getByTestId("set-library").hasAttribute("aria-current")).toBe(false);
    expect(nav.querySelectorAll("[aria-current]")).toHaveLength(1);
  });
});
