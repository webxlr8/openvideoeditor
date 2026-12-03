// Settings → Generation → Model catalog (extend-ai-generation-actions task 1.4), against the browser mock. The
// signature checks and refresh rules are tested natively in crates/ove-generate/tests/catalog_remote.rs.

import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { CatalogSettings } from "./CatalogSettings";

const fail = (e: { message: string }) => {
  throw new Error(e.message);
};

describe("model catalog settings (1.4)", () => {
  it("starts with refresh off and no address, says no release key is built in, and saves a change", async () => {
    render(<CatalogSettings onError={fail} />);
    const box = await screen.findByTestId<HTMLInputElement>("catalog-refresh");
    expect(box.checked).toBe(false);
    expect(screen.getByTestId<HTMLInputElement>("catalog-url").value).toBe("");
    expect(screen.getByTestId("catalog-settings").textContent).toContain(
      "only catalogs signed with a key you add",
    );
    fireEvent.click(box);
    await waitFor(() =>
      expect(
        screen.getByTestId<HTMLInputElement>("catalog-refresh").checked,
      ).toBe(true),
    );
    fireEvent.click(screen.getByTestId("catalog-check"));
    expect(
      (await screen.findByTestId("catalog-message")).textContent,
    ).toContain("embedded catalog is in use");
  });

  it("refuses an address that is not https", async () => {
    const errors: string[] = [];
    render(<CatalogSettings onError={(e) => errors.push(e.message)} />);
    const url = await screen.findByTestId<HTMLInputElement>("catalog-url");
    fireEvent.blur(url, { target: { value: "http://catalog.example/c.json" } });
    expect(
      (await screen.findByTestId("catalog-message")).textContent,
    ).toContain("https://");
    expect(errors.length).toBe(1);
  });
});
