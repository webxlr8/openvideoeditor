import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "./App";
import { PROJECT_TEMPLATES } from "./templates";

describe("template cards", () => {
  it("show each template's frame shape, what it makes and what to bring", async () => {
    render(<App />);
    fireEvent.click(screen.getByTestId("nav-templates"));
    await screen.findByTestId("templates-page");
    for (const t of PROJECT_TEMPLATES) {
      const card = screen.getByTestId(`template-${t.id}`);
      expect(card.textContent).toContain(t.description);
      expect(card.textContent).toContain(`Bring: ${t.bring}`);
      const frame = card.querySelector<HTMLElement>(".template-frame");
      expect(frame?.style.aspectRatio.replace(/\s/g, "")).toBe(t.aspect.replace(":", "/"));
    }
  });
});
