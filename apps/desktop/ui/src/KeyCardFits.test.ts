// The chat's "Connect your assistant" card scrolls inside the chat column when the window is short; its key field and
// Save key button keep their height instead of being squeezed to fit. Found in the app audit at 1024×640: the field
// and the button were 18 px tall (32 px and 30 px by design), the button's label cut at the top and bottom.
// Like EditorFits.test.ts, this loads the real style sheet and reads the rules.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

let style: HTMLStyleElement;
beforeEach(() => {
  style = document.createElement("style");
  style.textContent = readFileSync(join(__dirname, "styles.css"), "utf8");
  document.head.append(style);
  document.body.innerHTML = `
    <aside class="chat">
      <div class="key-card" id="card">
        <h3 id="title">Connect your assistant</h3>
        <p id="text">The assistant runs on your own Anthropic API key.</p>
        <ul id="list"><li>Sent to the assistant's provider…</li></ul>
        <input id="key" type="password" />
        <button class="btn primary" id="save">Save key</button>
      </div>
    </aside>`;
});
afterEach(() => {
  style.remove();
  document.body.innerHTML = "";
});

const css = (id: string) => getComputedStyle(document.getElementById(id) as HTMLElement);

describe("the chat's key card in a short window", () => {
  it("scrolls as a whole", () => {
    expect(css("card").overflowY).toBe("auto");
    expect(css("card").minHeight).toBe("0px");
  });

  it("does not squeeze its parts to fit", () => {
    for (const id of ["title", "text", "list", "key", "save"]) expect(css(id).flexShrink, id).toBe("0");
  });
});
