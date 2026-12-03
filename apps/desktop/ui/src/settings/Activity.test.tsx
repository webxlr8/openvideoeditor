// Settings → Activity and usage (task 6.4) and the Storage pane frame (task 6.5) of
// add-workspace-modes-and-background-access, against the browser mock. The grouping and the ledger totals are tested
// natively in apps/desktop/src-tauri/src/usage_view.rs.

import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { registerStorageEntry, StoragePane, storageEntries } from "../storage/StoragePane";
import { ActivitySettings } from "./ActivitySettings";

const fail = (e: { message: string }) => {
  throw new Error(e.message);
};

describe("activity and usage (6.4)", () => {
  it("lists the person's and an agent's changes with counts and the agent's name, and spend per chat", async () => {
    const spend = (cost: number, input: number) => ({ inputTokens: input, outputTokens: 10, cacheReadTokens: 0, costUsd: cost, turns: 1 });
    window.__oveMock!.activityUsage = {
      project: "Promo",
      groups: [
        { kind: "user", name: "You", revisions: 12, lastAt: 2 },
        { kind: "mcp", name: "Claude Code", revisions: 3, lastAt: 1 },
      ],
      chats: [
        { id: "c1", title: "cut the intro", spend: spend(0.2, 150) },
        { id: "c2", title: "add captions", spend: spend(0.3, 200) },
      ],
      total: { inputTokens: 350, outputTokens: 20, cacheReadTokens: 0, costUsd: 0.5, turns: 2 },
    };
    render(<ActivitySettings onError={fail} />);
    const groups = await screen.findByTestId("activity-groups");
    expect(groups.textContent).toContain("You");
    expect(screen.getByTestId("activity-group-user").textContent).toContain("12 changes");
    const agent = screen.getByTestId("activity-group-mcp").textContent;
    expect(agent).toContain("Claude Code");
    expect(agent).toContain("external agent");
    expect(agent).toContain("3 changes");
    expect(screen.getByTestId("activity-chats").textContent).toContain("cut the intro");
    expect(screen.getByTestId("activity-total").textContent).toContain("$0.50");
  });

  it("says so when no project is open", async () => {
    render(<ActivitySettings onError={fail} />);
    expect(await screen.findByTestId("activity-no-project")).toBeTruthy();
  });
});

describe("storage pane (6.5)", () => {
  it("lists the registered entries, a stub among them, in order", () => {
    const remove = registerStorageEntry({ id: "stub", title: "Stub entry", order: 15, render: () => <p>stub body</p> });
    try {
      expect(storageEntries().map((e) => e.id)).toEqual(["models", "stub", "derived"]);
      render(<StoragePane onError={fail} />);
      const stub = screen.getByTestId("storage-entry-stub");
      expect(stub.textContent).toContain("Stub entry");
      expect(stub.textContent).toContain("stub body");
      expect(screen.getByTestId("storage-entry-models")).toBeTruthy();
      expect(screen.getByTestId("storage-entry-derived")).toBeTruthy();
    } finally {
      remove();
    }
    expect(storageEntries().map((e) => e.id)).toEqual(["models", "derived"]);
  });
});
