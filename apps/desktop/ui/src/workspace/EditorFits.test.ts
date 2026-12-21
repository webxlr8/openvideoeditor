// The editor always fits the window (html and body never scroll, on purpose): no column may make it taller. Found in
// the release build: with four agents installed, the chat's "Use an assistant you already have" card grew the chat
// column, the editor grid grew with it and the timeline went below the window. These checks load the real style
// sheets into the document and read the rules that keep the editor inside the window.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

const SRC = join(__dirname, "..");
const SHEETS = ["styles.css", "workspace/workspace.css", "agents/agents.css"];

let style: HTMLStyleElement;
beforeEach(() => {
  style = document.createElement("style");
  style.textContent = SHEETS.map((f) => readFileSync(join(SRC, f), "utf8")).join("\n");
  document.head.append(style);
  document.body.innerHTML = `
    <div class="editor ws" id="editor">
      <div class="editor-main"><div class="viewer-area"><div class="project-bar" id="bar">
        <button class="project-name" id="name">Sample project</button>
        <div class="dropdown" id="aspect"></div>
        <button class="btn xp-open" id="export">Export</button>
      </div></div></div>
      <aside class="chat" id="chat">
        <div class="key-card" id="card">
          <div class="agent-lines"><div class="agent-line"><div class="head" id="head">
            <span class="names" id="names"><span>Claude</span><small>Anthropic</small></span>
            <span class="state ready">Ready · 2.1.319</span>
            <span class="agent-actions" id="actions"><button class="btn">Open in a terminal</button></span>
          </div></div></div>
        </div>
      </aside>
    </div>`;
});
afterEach(() => {
  style.remove();
  document.body.innerHTML = "";
});

const css = (id: string) => getComputedStyle(document.getElementById(id) as HTMLElement);

describe("the editor fits the window", () => {
  it("has one row the window's height, which no column's content can grow", () => {
    expect(css("editor").gridTemplateRows.replace(/\s+/g, "")).toMatch(/^minmax\(0(px)?,1fr\)$/);
    expect(css("editor").height).toBe("100%");
  });

  it("keeps the chat column inside that row, and its agent card scrolls inside the column", () => {
    expect(css("chat").minHeight).toBe("0px");
    expect(css("chat").overflow).toBe("hidden");
    expect(css("card").minHeight).toBe("0px");
    expect(css("card").overflowY).toBe("auto");
    expect(css("card").flexShrink).toBe("1");
  });
});

describe("agent rows in a narrow column", () => {
  it("keep the name beside its state and move the buttons, as a group, to their own row", () => {
    expect(css("head").flexWrap).toBe("wrap");
    expect(css("names").minWidth).not.toBe("0px");
    expect(css("actions").flexShrink).toBe("0");
    expect(css("actions").display).toBe("flex");
  });
});

describe("the viewer's project bar", () => {
  it("lets the project name give up its room before anything else (Export stays on the row)", () => {
    expect(css("name").flexShrink).toBe("1");
    expect(css("aspect").flexShrink).toBe("0");
    expect(css("export").flexShrink).toBe("0");
  });
});
