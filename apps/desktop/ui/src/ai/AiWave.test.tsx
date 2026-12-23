// A clip's AI actions, found in the UI pass before the alpha.
import { configure, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { commands } from "../bridge";
import { setLanguage, t } from "../i18n";
import { AiSection } from "./AiSection";
import { aiMenuItems } from "./aiActions";

// The app takes its time to answer on a busy machine.
configure({ asyncUtilTimeout: 10_000 });

afterEach(() => vi.restoreAllMocks());

describe("a clip's AI actions", () => {
  it("says in the interface language that an action without a reason is not available", () => {
    setLanguage("en-XA");
    try {
      const [item] = aiMenuItems([{ kind: "dub", label: "Dub", available: false, models: [] }], () => {});
      expect(item.label).toBe(`Dub — ${t("aiAction.unavailable")}`);
      expect(item.label).not.toContain("not available");
    } finally {
      setLanguage("en");
    }
  });

  it("says why the clip's actions could not be listed", async () => {
    vi.spyOn(commands, "clipActions").mockResolvedValue({
      status: "error",
      error: { code: "not_found", message: "There is no item i_gone." },
    });
    render(<AiSection itemId="i_gone" itemName="Gone" rev={0} audio={[]} />);
    expect((await screen.findByTestId("ai-actions-problem")).textContent).toBe("There is no item i_gone.");
  });
});
