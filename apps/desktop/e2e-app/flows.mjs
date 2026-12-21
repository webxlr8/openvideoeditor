// The user flows. Each flow starts on Home in a running app, makes its own project, and checks real outcomes: the
// project the native side holds (through the UI's own bridge), files in the bundle, files written by exports.
// The first flow is the exception: it starts where a new person does, on the welcome.
import assert from "node:assert/strict";
import { execFileSync, spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import path from "node:path";
import readline from "node:readline";
import { fileURLToPath } from "node:url";

import { RATE, add, clickTrack, levelDb, musicBed, noise, readWav, resampled, speechLike, writeWav } from "./lib/audio.mjs";
import { By, Key, sleep } from "./lib/session.mjs";
import { WINDOWS, bundleItems, captureScreen, ensureModels, ffprobe, hardwareGpu, logRecords, makeSpeech, revisionFiles, ssim, which } from "./lib/support.mjs";

/** axe-core for the browser (a test-only dependency, MPL-2.0). */
const AXE = path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "node_modules", "axe-core", "axe.min.js");

// ---------------------------------------------------------------------------------------------------------------
// Shared steps

/** Chooses who answers in the chat (`null`: the built-in assistant) and reopens the panel so it reads the choice. */
async function useAgent(app, id) {
  await app.invoke("onboarding_update", { change: { kind: "setAssistant", assistant: id ?? "api-key" } });
  if (await app.exists("chat")) await app.click("close-chat");
  await app.click("toggle-chat");
  await app.find("composer");
}

async function goHome(app) {
  if (await app.exists("go-home")) await app.click("go-home");
  await app.find("home");
}

/** Blank project from Home, renamed to `name` in the project bar. Returns the native project view. */
async function newProject(app, name) {
  await goHome(app);
  await app.click("nav-home");
  await app.click("home-blank");
  await app.find("editor");
  await app.click("project-name");
  const input = await app.find("input.project-name-input");
  await app.replaceText(input, name);
  await input.sendKeys(Key.ENTER);
  await app.waitFor(async () => (await app.text("project-name")) === name, `project renamed to ${name}`, 30000);
  const view = await app.waitFor(async () => {
    const p = await app.project();
    return p && p.name === name ? p : null;
  }, "the native project to have the new name");
  return view;
}

/** Imports files with the Media panel's Import button; the native open dialog is answered by OVE_E2E_DIALOGS. */
async function importWithButton(ctx, files) {
  const { app } = ctx;
  fs.writeFileSync(path.join(ctx.dialogs, "open.txt"), files.join("\n"));
  const before = (await app.project()).media.length;
  if (/[\\/]release[\\/]/i.test(ctx.appPath)) {
    // Release builds show the real open dialog (scripted dialogs are a debug-build feature): import through the
    // command the dialog's answer goes to.
    await app.invoke("import_media", { paths: files });
  } else {
    if (!(await app.exists("import"))) await app.click("rail-media");
    await app.click("import");
  }
  const view = await app.waitFor(async () => {
    const p = await app.project();
    return p.media.length >= before + files.length ? p : null;
  }, `${files.length} file(s) to be imported`, 60000);
  fs.rmSync(path.join(ctx.dialogs, "open.txt"), { force: true });
  await app.waitFor(async () => (await app.count("clip")) === view.items.length, "the new clips on the timeline");
  return view;
}

const itemsOn = (view, trackId) => view.items.filter((i) => i.trackId === trackId).sort((a, b) => a.start - b.start);
const mainClips = (view) => itemsOn(view, "t_main");

/** Clicks a timeline clip at a fraction of its width (selects it and moves the playhead there). */
async function clickClip(app, id, fraction = 0.5) {
  const el = await app.find(`[data-testid="clip"][data-id="${id}"]`);
  const r = await app.rect(el);
  await app.clickAt(el, Math.round(r.width * (fraction - 0.5)), 0);
  await app.waitFor(
    async () => (await el.getAttribute("class")).includes("selected"),
    `clip ${id} to be selected`,
  );
  return el;
}

async function detail(app, id) {
  return JSON.parse(await app.invoke("item_detail", { id }));
}

/** Pixels in the viewer canvas that are not black, out of a sample grid. */
async function litViewerPixels(app) {
  return app.driver.executeScript(`
    const c = document.querySelector('[data-testid="viewer-canvas"]');
    if (!c || !c.width || !c.height) return -1;
    const d = c.getContext("2d").getImageData(0, 0, c.width, c.height).data;
    let lit = 0;
    for (let y = 0; y < c.height; y += 8) for (let x = 0; x < c.width; x += 8) {
      const i = (y * c.width + x) * 4;
      if (d[i] + d[i + 1] + d[i + 2] > 30) lit++;
    }
    return lit;`);
}

/**
 * After `act` (something that moves the playhead or changes the picture) the viewer presents a new frame and, where
 * frames are streamed into the page, the canvas shows a real picture, not black.
 */
async function expectViewerFrame(ctx, act) {
  const { app } = ctx;
  const presented = async () => (await app.invoke("diagnostics")).viewer.presentedFrames;
  const before = await presented();
  await act();
  await app.waitFor(async () => (await presented()) > before, "the viewer to present a frame", 30000);
  // Asked now, not at launch: the native viewer attaches some seconds after the window appears.
  const backend = (await app.invoke("app_info")).viewerBackend;
  if (backend === "stream") {
    await app.waitFor(async () => (await litViewerPixels(app)) > 20, "a rendered frame in the viewer canvas", 30000);
  } else {
    // WebDriver cannot see a native surface under the page (the release workflow checks it on the real screen,
    // tools/preview-check.sh).
    ctx.log(`    native viewer (${backend}): checked through the presented-frame count`);
  }
}

/** Whether a step of the getting-started row is ticked. */
async function stepDone(app, step) {
  return (await (await app.find(`checklist-step-${step}`)).getAttribute("data-done")) === "true";
}

/** Every file named `name` under `dir`. */
/** The `n` functions with the most self time in a DevTools CPU profile, one line each (ms, share, name, place). */
function topFunctions(profile, n) {
  const self = new Map();
  const byId = new Map(profile.nodes.map((x) => [x.id, x]));
  const dt = profile.timeDeltas;
  profile.samples.forEach((id, i) => {
    const node = byId.get(id);
    const f = node.callFrame;
    const key = `${f.functionName || "(anonymous)"} ${f.url.split("/").pop()}:${f.lineNumber + 1}:${f.columnNumber + 1}`;
    self.set(key, (self.get(key) ?? 0) + (dt[i + 1] ?? 0) / 1000);
  });
  const total = [...self.values()].reduce((a, b) => a + b, 0);
  return [...self.entries()]
    .sort((a, b) => b[1] - a[1])
    .slice(0, n)
    .map(([k, ms]) => `      ${ms.toFixed(0).padStart(6)} ms ${((100 * ms) / total).toFixed(1).padStart(5)} %  ${k}`)
    .join("\n");
}

/** Per thread of a DevTools trace: the total time of each kind of top-level work, the busiest first. */
function traceSummary(events) {
  const names = new Map();
  for (const e of events) if (e.ph === "M" && e.name === "thread_name") names.set(`${e.pid}:${e.tid}`, e.args.name);
  const by = new Map();
  // Complete events only, not nested in another of the same thread (approximate: the outermost by start time).
  const open = new Map();
  for (const e of events.filter((x) => x.ph === "X" && x.dur).sort((a, b) => a.ts - b.ts)) {
    const key = `${e.pid}:${e.tid}`;
    const end = open.get(key) ?? 0;
    if (e.ts < end) continue;
    open.set(key, e.ts + e.dur);
    const t = names.get(key) ?? key;
    const m = by.get(t) ?? new Map();
    m.set(e.name, (m.get(e.name) ?? 0) + e.dur / 1000);
    by.set(t, m);
  }
  const lines = [];
  for (const [t, m] of [...by.entries()].sort((a, b) => [...b[1].values()].reduce((x, y) => x + y, 0) - [...a[1].values()].reduce((x, y) => x + y, 0)).slice(0, 6)) {
    const total = [...m.values()].reduce((x, y) => x + y, 0);
    const top = [...m.entries()].sort((a, b) => b[1] - a[1]).slice(0, 8).map(([n, ms]) => `${n} ${ms.toFixed(0)}`).join(", ");
    lines.push(`      ${t}: ${total.toFixed(0)} ms (${top})`);
  }
  return lines.join("\n");
}

function filesNamed(dir, name) {
  if (!fs.existsSync(dir)) return [];
  return fs
    .readdirSync(dir, { recursive: true })
    .map(String)
    .filter((f) => path.basename(f) === name)
    .map((f) => path.join(dir, f));
}

/** Opens a project from Home's project grid by name. */
async function openFromHome(app, name) {
  await goHome(app);
  await app.click("nav-projects");
  await app.waitFor(async () => {
    for (const card of await app.all("project-card")) {
      if ((await app.textOf(card)).includes(name)) {
        await card.click();
        return true;
      }
    }
    return false;
  }, `a project card named ${name}`);
  await app.find("editor");
  return app.waitFor(async () => {
    const p = await app.project();
    return p && p.name === name ? p : null;
  }, `${name} to open`);
}

/** The part of a project that must survive a restart: tracks, items and their timing. */
function shape(view) {
  return {
    name: view.name,
    rev: view.rev,
    items: view.items
      .map((i) => ({ id: i.id, track: i.trackId, kind: i.kind, start: i.start, end: i.end, trim: i.trimStart, text: i.text }))
      .sort((a, b) => a.id.localeCompare(b.id)),
  };
}

/**
 * An `ove mcp` session on the app's library, spoken to over stdio (JSON-RPC, one message per line), as an external
 * agent would. `request` returns the result; `call` runs a tool and returns its result.
 */
function startMcp(ctx, args, env = {}) {
  assert.ok(fs.existsSync(ctx.ove), `the ove command line is needed: ${ctx.ove} (cargo build -p ove-cli)`);
  const child = spawn(ctx.ove, ["--library", ctx.library, "mcp", ...args], { env: { ...ctx.env, ...env }, stdio: ["pipe", "pipe", "ignore"] });
  const lines = readline.createInterface({ input: child.stdout });
  const waiting = [];
  lines.on("line", (l) => waiting.shift()?.(l));
  let id = 0;
  const request = (method, params) =>
    new Promise((resolve, reject) => {
      // Long: `job_status` with `wait` returns when an export finishes, and debug-build exports on CI runners are slow.
      const timer = setTimeout(() => reject(new Error(`no reply to ${method}`)), 5 * 60 * 1000);
      waiting.push((l) => {
        clearTimeout(timer);
        const m = JSON.parse(l);
        if (m.error) reject(new Error(`${method}: ${JSON.stringify(m.error)}`));
        else resolve(m.result);
      });
      id += 1;
      child.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", id, method, params })}\n`);
    });
  return {
    request,
    call: (name, args) => request("tools/call", { name, arguments: args }),
    close: () => {
      child.stdin.end();
      child.kill();
    },
  };
}

// ---------------------------------------------------------------------------------------------------------------
// Export queue (extend-export-formats-and-queue): presets, the Exports panel, range renders

/** Streams of a media file as ffprobe reports them (codec, profile, pixel and sample formats), plus its duration. */
function probeFile(file) {
  const bin = process.env.OVE_E2E_FFPROBE || which("ffprobe");
  if (!bin) return null;
  const out = execFileSync(
    bin,
    [
      "-v", "error",
      "-show_entries",
      "stream=codec_type,codec_name,profile,pix_fmt,width,height,sample_fmt,sample_rate,bits_per_raw_sample,bits_per_sample:format=duration,format_name",
      "-of", "json", file,
    ],
    { encoding: "utf8" },
  );
  const j = JSON.parse(out);
  const streams = j.streams ?? [];
  return {
    video: streams.find((s) => s.codec_type === "video") ?? null,
    audio: streams.find((s) => s.codec_type === "audio") ?? null,
    duration: Number(j.format?.duration ?? 0),
    format: j.format?.format_name ?? "",
  };
}

/** Decodes every frame and sample with a full FFmpeg (as a player would); returns the errors it printed. */
function decodeErrors(file) {
  const bin = process.env.OVE_FIXTURE_FFMPEG || which("ffmpeg");
  if (!bin) return null;
  const r = spawnSync(bin, ["-v", "error", "-i", file, "-f", "null", "-"], { encoding: "utf8" });
  return r.status === 0 ? (r.stderr ?? "").trim() : `exit ${r.status}: ${(r.stderr ?? "").slice(-400)}`;
}

/**
 * Windows only: plays `file` muted for about a second through Windows' own media pipeline (the engine of the Media
 * Player app; `os-play.ps1`) and returns its one-line verdict ("…: PLAYS (…)"), or null on other systems.
 */
function osPlay(file) {
  if (!WINDOWS) return null;
  const script = path.join(path.dirname(fileURLToPath(import.meta.url)), "os-play.ps1");
  const r = spawnSync("powershell.exe", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", script, file], {
    encoding: "utf8",
    timeout: 60_000,
  });
  return `${r.stdout ?? ""}${r.stderr ?? ""}`.trim().split("\n").pop() ?? "";
}

/** Moves a file, also across drives (the runner's temp folder and the workspace can be on different drives). */
function moveFile(from, to) {
  try {
    fs.renameSync(from, to);
  } catch (e) {
    if (e.code !== "EXDEV") throw e;
    fs.copyFileSync(from, to);
    fs.unlinkSync(from);
  }
}

/** Integrated loudness (LUFS) of a file, measured with a full FFmpeg's EBU R128 filter. */
function integratedLoudness(file) {
  const bin = process.env.OVE_FIXTURE_FFMPEG || which("ffmpeg");
  if (!bin) return null;
  const r = spawnSync(bin, ["-hide_banner", "-nostats", "-i", file, "-af", "ebur128", "-f", "null", "-"], { encoding: "utf8" });
  const m = [...(r.stderr ?? "").matchAll(/I:\s+(-?[\d.]+) LUFS/g)].pop();
  return m ? Number(m[1]) : null;
}

/** Opens the export dialog with its presets loaded. */
async function openExportDialog(app) {
  await app.click("open-export");
  await app.find("export-dialog");
  await app.find("export-presets", 30000);
}

/** The dialog's summary of the current settings, once checked. */
async function exportSummary(app) {
  return app.waitFor(async () => {
    if (await app.exists("export-invalid")) throw new Error(`refused: ${await app.text("export-invalid")}`);
    return (await app.exists("export-summary")) ? (await app.text("export-summary")) || null : null;
  }, "the export settings to be checked");
}

/** Exports the open project with a preset through the dialog; waits for the job to finish and returns the file
 * (moved to the artefacts folder as `name`), the dialog's result line and the summary. */
async function exportWithPreset(ctx, project, preset, ext, name, timeout = 6 * 60 * 1000) {
  const { app } = ctx;
  await openExportDialog(app);
  await app.click(`export-preset-${preset}`);
  const summary = await exportSummary(app);
  await app.click("export-start");
  // The dialog ends in a result or an error; an error fails at once with its text instead of waiting out the timeout.
  const end = await app.waitFor(
    async () => ((await app.exists("export-done")) ? "done" : (await app.exists("export-error")) ? "error" : null),
    `export ${preset} to finish`,
    timeout,
    500,
  );
  if (end === "error") throw new Error(`export ${preset} failed: ${await app.text("export-error")}`);
  const done = await app.find("export-done");
  const line = (await app.textOf(done)).split("\n")[0];
  await app.clickText("Done", "export-dialog");
  await app.waitGone("export-dialog");
  const written = path.join(ctx.dialogs, "save", `${project}.${ext}`);
  assert.ok(fs.existsSync(written), `${written} exists`);
  const to = path.join(ctx.out, name);
  moveFile(written, to);
  return { file: to, line, summary };
}

/** Seconds an export took, from the dialog's or panel's result line ("… in 12.3 s"). */
const secondsIn = (line) => Number(/in ([\d.]+) s/.exec(line)?.[1] ?? NaN);

/** Opens the Exports panel from the rail and returns its job rows by status. */
async function exportRows(app) {
  if (!(await app.exists("exports-panel"))) await app.click("rail-exports");
  await app.find("exports-panel");
  const rows = [];
  for (const el of await app.all("export-job"))
    rows.push({ el, id: await el.getAttribute("data-id"), status: await el.getAttribute("data-status"), text: await app.textOf(el) });
  return rows;
}

/** Right-clicks the marked range in the ruler and picks a menu entry. */
async function rangeMenu(app, entry) {
  const range = await app.find("range");
  await app.scrollIntoView(range);
  // At the range's position in the page rather than on the element: WebKitGTK's driver calls the range overlay "not
  // interactable", also as a move origin (Edge's does not); the ruler under it takes the right-click either way.
  const r = await app.rect(range);
  await app.driver
    .actions({ async: true })
    .move({ x: Math.round(r.x + r.width / 2), y: Math.round(r.y + r.height / 2) })
    .contextClick()
    .perform();
  await app.click(`menu-${entry}`);
}

// ---------------------------------------------------------------------------------------------------------------
// Flows


/** Elements that stick out of their panel (or the window) and transport groups that overlap, as short descriptions.
 * The timeline's own scroller is left out: clips run past its edge on purpose. */
const LAYOUT_SCAN = `
const out = [];
const panels = [...document.querySelectorAll(".chat, .side-panel, .settings, .home-main, .transport, .modal, .key-card")];
const name = (el) => el.tagName.toLowerCase() + (el.dataset.testid ? "[" + el.dataset.testid + "]" : "") +
  (typeof el.className === "string" && el.className.trim() ? "." + el.className.trim().split(" ").filter(Boolean).slice(0, 2).join(".") : "");
for (const el of document.querySelectorAll("body *")) {
  const r = el.getBoundingClientRect();
  if (r.width < 2 || r.height < 2 || getComputedStyle(el).visibility === "hidden" || el.closest(".tl-scroll")) continue;
  const inside = panels.filter((p) => p !== el && p.contains(el));
  const edge = inside.length ? Math.min(...inside.map((p) => p.getBoundingClientRect().right)) : innerWidth;
  if (r.right > edge + 1 && r.left < edge) out.push(name(el) + " sticks out by " + Math.round(r.right - edge) + " px");
}
// Boxes that hold text meant to wrap (commands, cards, the chat and side panels) never hold content wider than
// themselves: that content is spilling, whether or not the box itself moved.
for (const el of document.querySelectorAll(".set-code, .key-card, .agent-line, .chat, .side-panel, .msg, .question-card")) {
  if (el.getBoundingClientRect().width > 0 && el.scrollWidth > el.clientWidth + 1)
    out.push(name(el) + " holds content " + (el.scrollWidth - el.clientWidth) + " px wider than itself");
}
// A group's controls can spill out of its grid cell, so compare the span of the controls, not the cells.
const span = (g) => {
  const rs = [...g.querySelectorAll("button, input, select, span, label")].map((c) => c.getBoundingClientRect()).filter((r) => r.width > 0);
  return rs.length
    ? { left: Math.min(...rs.map((r) => r.left)), right: Math.max(...rs.map((r) => r.right)),
        top: Math.min(...rs.map((r) => r.top)), bottom: Math.max(...rs.map((r) => r.bottom)) }
    : null;
};
for (const bar of document.querySelectorAll(".transport, .viewer-toolbar")) {
  const groups = [...bar.children].map((e) => [e, span(e)]).filter(([, r]) => r);
  for (let i = 0; i < groups.length; i++)
    for (let j = i + 1; j < groups.length; j++)
      if (groups[i][1].right > groups[j][1].left + 1 && groups[j][1].right > groups[i][1].left + 1 &&
          groups[i][1].bottom > groups[j][1].top + 1 && groups[j][1].bottom > groups[i][1].top + 1)
        out.push(name(groups[i][0]) + " overlaps " + name(groups[j][0]));
}
// The viewer's toolbar may wrap on a narrow viewer, but the picture sits below it, never under it.
const pic = document.querySelector("[data-testid='viewer-rect']");
for (const bar of document.querySelectorAll(".viewer-toolbar")) {
  const b = bar.getBoundingClientRect(), p = pic && pic.getBoundingClientRect();
  if (p && p.height > 0 && b.height > 0 && b.bottom > p.top + 1) out.push("div.viewer-toolbar covers the picture by " + Math.round(b.bottom - p.top) + " px");
}
return [...new Set(out)].slice(0, 12);
`;

/** Puts a long install path with nothing to break at into every command and configuration box. */
const LONG_PATHS = `
// Longer than any panel is wide (about 1,200 px of monospace), so a box that cannot wrap it shows at every size.
const path = ["C:", "Users", "firstname.lastname.of.a.long.account", "AppData", "Local", "Programs", "OpenVideoEditor",
  "versions", "0.1.0-alpha.2-windows-x64-installed-for-this-user", "resources", "bin", "ove.exe"].join(String.fromCharCode(92));
for (const el of document.querySelectorAll("[data-testid^='agent-instructions-'], [data-testid^='connector-snippet-']"))
  el.textContent += " " + path;
`;

// ---------------------------------------------------------------------------------------------------------------
// Audio checks (add-audio-intelligence 5.1 and 5.2, add-audio-mixing-and-monitoring 7.1 and 7.2)

/** Whether the app's model store (`OVE_MODELS_DIR`) holds these files of a model; the model steps run only then. */
function modelFiles(id, files) {
  const root = process.env.OVE_MODELS_DIR;
  return Boolean(root) && files.every((f) => filesNamed(path.join(root, id), f).length > 0);
}

/** Ctrl-clicks `el` at an offset from its centre. Pointer events with the modifier set, sent to the element: on
 * Windows, WebDriver's modifier keys do not reach the page's pointer events in the app's WebView2. */
async function ctrlClick(app, el, x = 0, y = 0) {
  await app.scrollIntoView(el);
  await app.driver.executeScript(
    `const el = arguments[0];
     const r = el.getBoundingClientRect();
     const o = { bubbles: true, cancelable: true, button: 0, ctrlKey: true, pointerId: 1,
       clientX: r.left + r.width / 2 + arguments[1], clientY: r.top + r.height / 2 + arguments[2] };
     el.dispatchEvent(new PointerEvent("pointerdown", o));
     window.dispatchEvent(new PointerEvent("pointerup", o));`,
    el,
    x,
    y,
  );
}

/** Right-clicks a timeline clip and picks a menu entry. */
async function clipMenu(app, id, entry) {
  const el = await app.find(`[data-testid="clip"][data-id="${id}"]`);
  await app.scrollIntoView(el);
  const r = await app.rect(el);
  await app.driver
    .actions({ async: true })
    .move({ origin: "viewport", x: Math.round(r.x + r.width / 2), y: Math.round(r.y + r.height / 2) })
    .contextClick()
    .perform();
  await app.click(`menu-${entry}`);
}

/** Integrated loudness and true peak of a file with a full FFmpeg's EBU R128 filter. */
function ebur128(file) {
  const bin = process.env.OVE_FIXTURE_FFMPEG || which("ffmpeg");
  assert.ok(bin, "a full ffmpeg is needed to measure loudness: set OVE_FIXTURE_FFMPEG");
  const r = spawnSync(bin, ["-hide_banner", "-nostats", "-i", file, "-af", "ebur128=peak=true", "-f", "null", "-"], {
    encoding: "utf8",
  });
  const i = [...(r.stderr ?? "").matchAll(/I:\s+(-?[\d.]+) LUFS/g)].pop();
  const tp = [...(r.stderr ?? "").matchAll(/Peak:\s+(-?[\d.]+) dBFS/g)].pop();
  return { lufs: i ? Number(i[1]) : null, truePeak: tp ? Number(tp[1]) : null };
}

/** `ove audio loudness` of a file, through the command line under test. */
function oveLoudness(ctx, project, file) {
  const r = spawnSync(ctx.ove, ["--library", ctx.library, "--json", "audio", "loudness", project, file], {
    encoding: "utf8",
    env: ctx.env,
  });
  assert.equal(r.status, 0, `ove audio loudness: ${r.stderr}`);
  return JSON.parse(r.stdout.trim().split("\n").pop());
}

/** Exports the open project from the Export dialog with a preset and an optional loudness target; returns the file. */
async function exportAudio(ctx, project, preset, ext, name, loudness = null, timeout = 8 * 60 * 1000) {
  const { app } = ctx;
  await openExportDialog(app);
  await app.click(`export-preset-${preset}`);
  if (loudness !== null) await app.select("export-loudness", String(loudness));
  const summary = await exportSummary(app);
  const t0 = Date.now();
  await app.click("export-start");
  const done = await app.find("export-done", timeout);
  const seconds = (Date.now() - t0) / 1000;
  const line = (await app.textOf(done)).split("\n")[0];
  await app.clickText("Done", "export-dialog");
  await app.waitGone("export-dialog");
  const written = path.join(ctx.dialogs, "save", `${project}.${ext}`);
  assert.ok(fs.existsSync(written), `${written} exists`);
  const to = path.join(ctx.out, name);
  moveFile(written, to);
  return { file: to, line, summary, seconds };
}

/** Where a clip's source second `s` is on the timeline, and back: start, trim and speed of an item detail. */
const sourceAt = (d, t) => (d.trimStart ?? 0) + (t - d.startTime) * (d.playbackSpeed ?? 1);

/** Makes a video file with a test pattern and this sound (16-bit WAV; `null`: no sound) with a full FFmpeg. */
function videoWithSound(ffmpeg, wav, out, seconds) {
  const sound = wav ? ["-i", wav, "-c:a", "pcm_s16le", "-shortest"] : ["-an"];
  const r = spawnSync(
    ffmpeg,
    ["-v", "error", "-y", "-f", "lavfi", "-i", `testsrc2=s=320x180:r=10:d=${seconds}`, ...sound, "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", out],
    { encoding: "utf8" },
  );
  assert.equal(r.status, 0, `ffmpeg: ${r.stderr}`);
  return out;
}

export const FLOWS = [
  {
    name: "first run: the welcome's three screens, Try the sample, a picture in the viewer, Cut ticked by a split",
    // The runner leaves the welcome up for this flow.
    firstRun: true,
    async run(ctx) {
      let { app } = ctx;
      const clean = await app.exists("welcome");
      if (clean) {
        assert.equal((await app.invoke("onboarding_state")).welcome, "pending", "no onboarding state yet");
        ctx.log("    clean profile: the welcome is shown before Home");
      } else {
        // A profile that has run the app before (a developer's Windows machine): the same screens from Help.
        ctx.log("    not a clean profile: the welcome is reopened from Help");
        await goHome(app);
        await app.click("help");
        await app.click("help-welcome");
      }

      // Three screens, Skip on each, and nothing to type a key into.
      const noFields = async () =>
        assert.equal(
          await app.count('[data-testid="welcome"] input, [data-testid="welcome"] textarea'),
          0,
          "no key is asked for",
        );
      for (const [n, screen] of ["what", "assistant", "privacy"].entries()) {
        if (n > 0) await app.click("welcome-next");
        await app.find(`welcome-screen-${screen}`);
        await app.find("welcome-skip");
        await noFields();
        await sleep(250); // a painted frame for the capture
        await app.saveArtefacts(ctx.out, `welcome-${n + 1}-${screen}`);
      }
      const privacy = (await app.text("welcome-privacy")).replace(/\s+/g, " ");
      assert.match(privacy, /Media files stay on this computer/);
      assert.match(privacy, /timeline, frames of your video, sound measurements and transcripts go to that assistant's provider/);
      assert.match(privacy, /Nothing is sent when no assistant is chosen/);
      assert.equal(await app.count("welcome-next"), 0, "the third screen is the last");

      // Try the sample: the editor opens a project that already holds a cut, a title, captions and a transition.
      await app.click("welcome-sample");
      await app.find("editor");
      await app.waitGone("welcome");
      let view = await app.waitFor(async () => {
        const p = await app.project();
        return p && p.name.startsWith("Sample project") ? p : null;
      }, "the sample project to open", 30000);
      assert.equal(path.dirname(fs.realpathSync.native(view.bundle)), ctx.library, "the sample is a project in the library");
      const clip = path.join(view.bundle, "media", "sample-clip.mp4");
      assert.ok(fs.existsSync(clip) && fs.statSync(clip).size > 100000, "the project has its own copy of the clip");
      const [first, second] = mainClips(view);
      assert.equal(mainClips(view).length, 2, "a cut: two clips on Main");
      assert.equal(first.mediaId, second.mediaId, "both from the sample clip");
      assert.ok(second.trimStart > first.end - first.start, "part of the source is cut out");
      assert.ok(second.transitionIn > 0, "a transition at the cut");
      assert.equal(view.items.filter((i) => i.kind === "text").length, 1, "a title");
      assert.ok(view.items.filter((i) => i.kind === "caption").length >= 2, "captions");
      assert.equal(view.media[0].status, "online");
      await app.waitFor(async () => (await app.count("clip")) === view.items.length, "the sample's clips on the timeline");
      await app.waitFor(async () => (await app.project()).media[0].thumbnail, "a thumbnail of the sample clip", 30000);
      // The viewer shows the sample's picture.
      await expectViewerFrame(ctx, () => clickClip(app, first.id, 0.5));
      assert.equal(await app.count("region-error"), 0);
      await app.saveArtefacts(ctx.out, "sample-project");
      if (clean) assert.equal((await app.invoke("onboarding_state")).welcome, "finished");

      // The guided first edit: the row is there (reopened from Help when an earlier run closed it), and what the
      // sample already holds ticked nothing.
      if (!(await app.exists("checklist"))) {
        await app.click("help");
        await app.click("help-getting-started");
      }
      await app.find("checklist");
      if (clean) {
        for (const s of ["import", "cut", "title", "captions", "export"]) {
          assert.equal(await stepDone(app, s), false, `${s} is not ticked yet`);
        }
      }
      // Cut: split the second clip where it is clicked. Nothing else is pressed.
      await clickClip(app, second.id, 0.5);
      await app.click("split");
      view = await app.waitFor(async () => {
        const p = await app.project();
        return mainClips(p).length === 3 ? p : null;
      }, "the split");
      await app.waitFor(() => stepDone(app, "cut"), "Cut to be ticked by the split");
      assert.ok((await app.invoke("onboarding_state")).stepsDone.includes("cut"), "the tick is in the native state");
      ctx.log(`    getting started: ${await app.text("checklist-count")} after the split`);

      // Closed, then back from Help with the same tick.
      await app.click("checklist-close");
      await app.waitGone("checklist");
      await app.click("help");
      await app.click("help-getting-started");
      await app.find("checklist");
      assert.equal(await stepDone(app, "cut"), true, "Cut is still ticked after closing and reopening");
      // Help also lists the shortcuts.
      await app.click("help");
      await app.click("help-shortcuts");
      await app.find("shortcuts-overlay");
      await app.keys(Key.ESCAPE);
      await app.waitGone("shortcuts-overlay");
      // Left closed: the other flows run as for a person who is past the first edit.
      await app.click("checklist-close");
      await app.waitGone("checklist");

      // The state is the app's own file, and the next launch does not show the welcome again.
      if (clean && !WINDOWS) {
        // The runner's fresh home (Windows keeps the real profile folders).
        const files = filesNamed(path.join(ctx.work, "home"), "onboarding.json");
        assert.equal(files.length, 1, `onboarding.json in the app's configuration folder: ${files}`);
        const saved = JSON.parse(fs.readFileSync(files[0], "utf8"));
        assert.equal(saved.welcome, "finished");
        assert.ok(saved.stepsDone.includes("cut") && saved.checklistClosed === true, JSON.stringify(saved));
      }
      await ctx.restart();
      app = ctx.app;
      assert.equal(app.welcomeShown, false, "the welcome does not return at the next launch");
      assert.equal(await app.count("checklist"), 0, "the closed checklist stays closed");
      assert.ok((await app.invoke("onboarding_state")).stepsDone.includes("cut"));
      // Home has the Help entry too, with the same four things.
      await app.click("nav-home");
      await app.click("help");
      for (const entry of ["getting-started", "welcome", "sample", "shortcuts"]) await app.find(`help-${entry}`);
      await sleep(250); // a painted frame for the capture
      await app.saveArtefacts(ctx.out, "home-help");
      await app.click("help-shortcuts");
      await app.find("bind-split"); // Settings, on Shortcuts
      // A second copy from Home: the first keeps its split.
      await app.click("nav-home");
      await app.click("home-sample");
      await app.find("editor");
      const copy = await app.waitFor(async () => {
        const p = await app.project();
        return p && p.bundle !== view.bundle && p.name.startsWith("Sample project") ? p : null;
      }, "a second copy of the sample", 30000);
      assert.equal(mainClips(copy).length, 2, "the second copy is the sample as shipped");
      const firstCopy = bundleItems(view.bundle).filter((i) => i.trackId === "t_main");
      assert.equal(firstCopy.length, 3, "the first copy keeps its split");
    },
  },

  {
    name: "home: renders; What's new and Send feedback open and close; project search",
    async run(ctx) {
      const { app } = ctx;
      await goHome(app);
      await app.find("home-prompt");
      await app.click("nav-changelog");
      await app.find("whats-new");
      assert.match(await app.text("whats-new-limitations"), /\S/, "known limitations are listed");
      await app.keys(Key.ESCAPE);
      await app.waitGone("whats-new");

      await app.click("nav-feedback");
      await app.find("feedback-dialog");
      await app.type("feedback-text", "Export stopped halfway.");
      await app.waitFor(async () => (await app.text("feedback-env")).includes("startup: app"), "the environment in the report");
      await app.keys(Key.ESCAPE);
      await app.waitGone("feedback-dialog");

      // Two projects to search between.
      for (const n of ["Search Alpha", "Search Beta"]) await newProject(app, n);
      await goHome(app);
      await app.type("home-search", "alpha");
      await app.find("projects-page");
      await app.waitFor(async () => {
        const cards = await app.all("project-card");
        const names = await Promise.all(cards.map((c) => app.textOf(c)));
        return names.length === 1 && names[0].includes("Search Alpha");
      }, "only Search Alpha to match 'alpha'");
      await app.type("home-search", "no such project zz");
      await app.find("search-empty");
      assert.equal(await app.count("project-card"), 0);
      await app.type("home-search", "search");
      await app.waitFor(async () => (await app.count("project-card")) === 2, "both projects to match 'search'");
    },
  },

  {
    name: "project: create a blank project; the editor opens and the bundle is on disk",
    async run(ctx) {
      const { app } = ctx;
      const view = await newProject(app, "Blank E2E");
      assert.equal(path.dirname(fs.realpathSync.native(view.bundle)), ctx.library, "the bundle is in the library");
      assert.ok(fs.existsSync(path.join(view.bundle, "project.json")), "project.json exists");
      assert.ok(view.tracks.length >= 2, "starter tracks");
      for (const t of view.tracks) await app.find(`track-${t.name}`);
      await app.find("viewer-area");
      await app.find("timeline");
      assert.equal(view.items.length, 0);
    },
  },

  {
    name: "hints: empty panels say what they are for and offer one action; a starter prompt fills the message box",
    async run(ctx) {
      const { app } = ctx;
      await newProject(app, "Hints E2E");
      // Captions in a project without captions (and, here, without media): what captions do, and one action.
      await app.click("rail-captions");
      assert.match(await app.text("hint-captions"), /Captions put the spoken words on screen/);
      assert.equal(await app.text("hint-captions-action"), "Import media");
      assert.equal(await app.count('[data-testid="hint-captions"] button'), 1, "one action");
      // Text: the action adds a title, and the hint goes.
      await app.click("rail-text");
      await app.find("hint-text");
      await app.saveArtefacts(ctx.out, "hint-text");
      await app.click("hint-text-action");
      await app.waitFor(async () => (await app.project()).items.some((i) => i.kind === "text"), "a title from the hint");
      await app.waitGone("hint-text");
      // Media: the action is the import (the native file picker is answered by OVE_E2E_DIALOGS).
      fs.writeFileSync(path.join(ctx.dialogs, "open.txt"), ctx.media.video);
      await app.click("rail-media");
      await app.click("hint-media-action");
      const view = await app.waitFor(async () => {
        const p = await app.project();
        return p.media.length === 1 ? p : null;
      }, "the import from the Media hint", 60000);
      fs.rmSync(path.join(ctx.dialogs, "open.txt"), { force: true });
      // A panel that works on a clip: with nothing selected it offers the first clip, and stays open.
      await app.keys(Key.ESCAPE);
      await app.click("rail-transitions");
      assert.equal(await app.text("hint-transitions-action"), "Select the first clip");
      await app.click("hint-transitions-action");
      const [clip] = mainClips(view);
      await app.waitFor(
        async () => (await (await app.find(`[data-testid="clip"][data-id="${clip.id}"]`)).getAttribute("class")).includes("selected"),
        "the first clip to be selected",
      );
      await app.find("panel-transitions");
      await app.waitGone("hint-transitions");

      // An empty chat: three examples; a tap puts the words in the message box and sends nothing.
      if (!(await app.exists("chat"))) await app.click("toggle-chat");
      await app.find("starters");
      assert.equal(await app.count('[data-testid^="starter-"].starter'), 3, "three examples");
      const example = await app.text("starter-1");
      await app.click("starter-1");
      const composer = await app.find("composer");
      await app.waitFor(async () => (await composer.getAttribute("value")) === example, "the example in the message box");
      await app.click("starter-what");
      assert.match(await app.text("starter-answer"), /one undo step/);
      await app.saveArtefacts(ctx.out, "starter-prompts");
      await sleep(500);
      assert.equal(await app.count("msg-user"), 0, "nothing was sent");
      assert.equal(await app.count("starters"), 1, "the chat is still empty");
      // The message box is left empty for the next flow's project.
      await app.replaceText(composer, "");
    },
  },

  {
    name: "media: Import button and window drop add clips with thumbnails",
    async run(ctx) {
      const { app, media } = ctx;
      // The Import button runs the real import command; only the native file picker is answered by the
      // OVE_E2E_DIALOGS hook (WebDriver cannot reach native dialogs). The second import goes through the route
      // a window drop takes (`open-paths-requested`, the event the native drop handler emits), because WebDriver
      // cannot drop OS files either.
      const created = await newProject(app, "Import E2E");
      const revsBefore = revisionFiles(created.bundle).length;
      let view = await importWithButton(ctx, [media.video]);
      assert.equal(mainClips(view).length, 1, "one clip on Main");
      await app.emit("open-paths-requested", { paths: [media.video2, media.audio] });
      view = await app.waitFor(async () => {
        const p = await app.project();
        return p.media.length === 3 ? p : null;
      }, "the dropped files to be imported", 60000);
      assert.equal(mainClips(view).length, 2, "the dropped video follows on Main");
      assert.ok(view.items.some((i) => i.kind === "audio"), "the WAV is on an audio track");
      await app.waitFor(async () => (await app.count("clip")) === view.items.length, "every item drawn on the timeline");
      // Thumbnails: every video clip on the timeline and its media card show one.
      await app.waitFor(async () => {
        const p = await app.project();
        return p.media.filter((m) => m.kind === "video").every((m) => m.thumbnail);
      }, "video thumbnails", 30000);
      for (const clip of mainClips(view)) {
        const el = await app.find(`[data-testid="clip"][data-id="${clip.id}"]`);
        await app.waitFor(async () => (await el.getCssValue("background-image")).includes("url("), `a thumbnail on clip ${clip.name}`);
      }
      // The imported clip is selected (its properties show); the Media panel lists the files.
      await app.click("rail-media");
      await app.waitFor(async () => (await app.count("media-card")) === 3, "three media cards");
      const imgs = await app.all('[data-testid="media-card"] img');
      assert.ok(imgs.length >= 2, `media cards with thumbnails: ${imgs.length}`);
      assert.ok(revisionFiles(view.bundle).length >= revsBefore + 2, "each import is a revision on disk");
      const tsx = fs.readFileSync(path.join(view.bundle, "timeline.tsx"), "utf8");
      assert.match(tsx, /h264_longgop/, "the projection on disk lists the imported clip");
    },
  },

  {
    name: "timeline: select, split, trim, move, duplicate, delete, undo/redo, History restore",
    async run(ctx) {
      const { app, media } = ctx;
      await newProject(app, "Timeline E2E");
      let view = await importWithButton(ctx, [media.video]);
      const [clip] = mainClips(view);
      const length = clip.end - clip.start;

      // Select + split at the middle (clicking a clip selects it and moves the playhead there).
      await clickClip(app, clip.id, 0.5);
      await app.find("inspector");
      await app.click("split");
      view = await app.waitFor(async () => {
        const p = await app.project();
        return mainClips(p).length === 2 ? p : null;
      }, "the split");
      let [a, b] = mainClips(view);
      assert.ok(Math.abs(a.end - b.start) < 0.05, "the halves meet");
      assert.ok(Math.abs(a.end - (clip.start + length / 2)) < 0.3, `split where clicked (at ${a.end} s)`);
      assert.ok(Math.abs(b.end - a.start - length) < 0.05, "the halves cover the original clip");
      await app.waitFor(async () => (await app.count("clip")) === view.items.length, "both halves drawn");

      // Trim the second half's end edge to the left.
      await clickClip(app, b.id, 0.5);
      const handle = await app.find(`[data-testid="clip"][data-id="${b.id}"] [data-testid="trim-end"]`);
      await app.click("snap-toggle"); // no snapping, so the edge lands where it is dropped
      await app.drag(handle, -40, 0);
      view = await app.waitFor(async () => {
        const p = await app.project();
        const nb = p.items.find((i) => i.id === b.id);
        // The start stays: a grab that missed the handle would move the clip, which also brings its end in.
        return nb && nb.end < b.end - 0.1 && Math.abs(nb.start - b.start) < 1e-6 ? p : null;
      }, "the trim");
      b = view.items.find((i) => i.id === b.id);

      // Move it right.
      const startBefore = b.start;
      const lengthBefore = b.end - b.start;
      await app.drag(await app.find(`[data-testid="clip"][data-id="${b.id}"]`), 60, 0);
      view = await app.waitFor(async () => {
        const p = await app.project();
        const nb = p.items.find((i) => i.id === b.id);
        return nb && nb.start > startBefore + 0.1 ? p : null;
      }, "the move");
      b = view.items.find((i) => i.id === b.id);
      assert.ok(Math.abs(b.end - b.start - lengthBefore) < 0.05, "a move keeps the length");

      // Duplicate, then delete the copy.
      await clickClip(app, b.id, 0.5);
      await app.click("insp-duplicate");
      view = await app.waitFor(async () => {
        const p = await app.project();
        return mainClips(p).length === 3 ? p : null;
      }, "the duplicate");
      const copy = mainClips(view).find((i) => i.id !== a.id && i.id !== b.id);
      await clickClip(app, copy.id, 0.5);
      await app.click("insp-delete");
      view = await app.waitFor(async () => {
        const p = await app.project();
        return mainClips(p).length === 2 && !p.items.some((i) => i.id === copy.id) ? p : null;
      }, "the delete");
      await app.waitFor(async () => (await app.count("clip")) === view.items.length, "the timeline to redraw");

      // Undo brings the copy back, redo removes it again.
      await app.click("undo");
      await app.waitFor(async () => mainClips(await app.project()).length === 3, "undo of the delete");
      await app.waitFor(async () => (await app.count(`[data-testid="clip"][data-id="${copy.id}"]`)) === 1, "the copy drawn again");
      await app.click("redo");
      await app.waitFor(async () => mainClips(await app.project()).length === 2, "redo of the delete");

      // History lists the revisions; restoring to before the split gives back the single clip.
      await app.click("history");
      await app.find("history-list");
      const rows = await app.all("history-row");
      const texts = await Promise.all(rows.map((r) => app.textOf(r)));
      ctx.log(`    history: ${texts.map((t) => t.split("\n").slice(0, 2).join(" ")).join(" | ")}`);
      assert.ok(rows.length >= 7, `history rows: ${rows.length}`);
      const split = texts.findIndex((t) => /split/i.test(t));
      assert.ok(split >= 0, "the split is in the history");
      await rows[split].click();
      await app.click("history-restore");
      view = await app.waitFor(async () => {
        const p = await app.project();
        return mainClips(p).length === 1 ? p : null;
      }, "the restore to before the split");
      const restored = mainClips(view)[0];
      assert.ok(Math.abs(restored.end - restored.start - length) < 0.05, "the original clip is back");
      if (await app.exists("history-panel")) await app.keys(Key.ESCAPE);
      if (await app.exists("history-panel")) await app.click('[data-testid="history-panel"] button[aria-label="Close"]');
      await app.click("snap-toggle");
    },
  },

  {
    name: "edit verbs: slip, slide, roll (two-up frames within 100 ms), ripple delete, insert, overwrite, J and L cuts; each is one Undo",
    async run(ctx) {
      const { app, media } = ctx;
      await newProject(app, "Two-up E2E");
      let view = await importWithButton(ctx, [media.video]);
      const [clip] = mainClips(view);
      // Three pieces, so the middle one has neighbours (cut at a third and two thirds; the split itself is checked by
      // the timeline flow).
      const third = (clip.end - clip.start) / 3;
      await app.invoke("split_item", { id: clip.id, at: clip.start + third });
      const two = mainClips(await app.project()).sort((a, b) => a.start - b.start);
      await app.invoke("split_item", { id: two[1].id, at: clip.start + 2 * third });
      await app.waitFor(async () => (await app.count(`[data-testid="clip"]`)) >= 6, "the pieces drawn");
      view = await app.project();
      const [, mid, right] = mainClips(view).sort((a, b) => a.start - b.start);
      await app.click("snap-toggle");
      await app.keys("t");
      await app.waitFor(async () => (await (await app.find("timeline")).getAttribute("data-tool")) === "trim", "the trim tool");

      // Holds a drag on `el` (press, then `steps` moves of `dx` pixels with a pause after each), and reads the two-up
      // view after each move: the latency of the pair on screen, and which items it shows.
      const held = async (target, dx, steps, alt, from = { x: 0, y: 0 }) => {
        const el = await target;
        await app.scrollIntoView(el);
        const r = await app.rect(el);
        const x0 = Math.round(r.x + r.width / 2 + from.x);
        const y0 = Math.round(r.y + r.height / 2 + from.y);
        let chain = app.driver.actions({ async: true });
        if (alt) chain = chain.keyDown(Key.ALT);
        await chain.move({ origin: "viewport", x: x0, y: y0 }).press().perform();
        const latencies = [];
        const core = [];
        let items = null;
        let shown = 0;
        for (let i = 1; i <= steps; i++) {
          await app.driver.actions({ async: true }).move({ origin: "viewport", x: x0 + dx * i, y: y0, duration: 10 }).perform();
          const t = await app.waitFor(async () => {
            const box = await app.driver.findElements(By.css('[data-testid="two-up"]'));
            if (!box.length) return null;
            const n = Number(await box[0].getAttribute("data-shown"));
            return n > shown ? box[0] : null;
          }, `two-up frames after move ${i}`, 5000, 10);
          shown = Number(await t.getAttribute("data-shown"));
          latencies.push(Number(await t.getAttribute("data-latency")));
          core.push(Number(await t.getAttribute("data-core-ms")));
          items = [
            await (await app.find("two-up-left")).getAttribute("data-item"),
            await (await app.find("two-up-right")).getAttribute("data-item"),
          ];
          await sleep(120);
        }
        let end = app.driver.actions({ async: true }).release();
        if (alt) end = end.keyUp(Key.ALT);
        await end.perform();
        await app.waitFor(async () => !(await app.exists("two-up")), "the normal view after release");
        return { latencies, items, core };
      };
      const report = async (what, l, core) => {
        const s = [...l].sort((a, b) => a - b);
        const med = s[Math.floor(s.length / 2)];
        const c = [...core].sort((a, b) => a - b);
        ctx.log(
          `    ${what}: ${l.length} moves; pointer move to both frames on screen: median ${med.toFixed(1)} ms, max ${s[s.length - 1].toFixed(1)} ms; core: median ${c[Math.floor(c.length / 2)].toFixed(1)} ms`,
        );
        ctx.twoUp = { ...(ctx.twoUp ?? {}), [what]: l };
        // The 100 ms budget is for a computer with a GPU; without one the frames are composited on the CPU.
        const hw = await hardwareGpu(app);
        if (hw.gpu) assert.ok(s[s.length - 1] <= 100, `${what}: both frames within 100 ms (${l.map((x) => x.toFixed(0)).join(", ")})`);
        else ctx.skip(`${what}: the 100 ms two-up budget (max ${s[s.length - 1].toFixed(1)} ms here; ${hw.reason})`);
      };
      const clipEl = (id) => app.find(`[data-testid="clip"][data-id="${id}"]`);

      // Every verb is one revision, and one Undo gives the project back as it was (add-edit-planners-and-links 6.2).
      const snapshot = (p) => JSON.stringify([...p.items].sort((a, b) => a.id.localeCompare(b.id)).map((i) => [i.id, i.trackId, i.start, i.end, i.trimStart]));
      const oneStep = async (what, action) => {
        const before = await app.project();
        const result = await action();
        const after = await app.waitFor(async () => {
          const p = await app.project();
          return p.rev !== before.rev && snapshot(p) !== snapshot(before) ? p : null;
        }, `${what} applied`);
        const history = await app.invoke("project_history");
        await app.click("undo");
        await app.waitFor(async () => snapshot(await app.project()) === snapshot(before), `one Undo reverts the ${what}`);
        ctx.log(`    ${what}: one revision (${after.items.length} items), one Undo restores it (history ${Array.isArray(history) ? history.length : "?"} entries)`);
        return result;
      };

      // Slip the middle piece: its new first and last frames.
      const slip = await oneStep("slip", () => held(clipEl(mid.id), -12, 8, false));
      assert.deepEqual(slip.items, [mid.id, mid.id], "a slip shows the item's own first and last frames");
      await report("slip", slip.latencies, slip.core);
      // Slide it (Alt): the neighbours' frames at its new edges.
      const slide = await oneStep("slide", () => held(clipEl(mid.id), 6, 8, true));
      ctx.log(`    slide shows ${slide.items.join(" | ")}`);
      await report("slide", slide.latencies, slide.core);
      // Roll the edit point between the middle and the right piece.
      await clickClip(app, mid.id, 0.5);
      const roll = await oneStep("roll", async () =>
        held(await app.find(`[data-testid="clip"][data-id="${mid.id}"] [data-testid="trim-end"]`), 6, 8, false),
      );
      assert.deepEqual(roll.items, [mid.id, right.id], "a roll shows the frames either side of the edit point");
      await report("roll", roll.latencies, roll.core);

      // Back to the select tool for the other verbs.
      await app.keys("v");
      await app.waitFor(async () => (await (await app.find("timeline")).getAttribute("data-tool")) === "select", "the select tool");
      // Ripple delete (Shift+Delete) of the middle piece: later pieces close up, the linked sound goes too.
      await clickClip(app, mid.id, 0.5);
      await oneStep("ripple delete", async () => {
        await app.driver.actions({ async: true }).keyDown(Key.SHIFT).sendKeys(Key.DELETE).keyUp(Key.SHIFT).perform();
        const p = await app.waitFor(async () => {
          const q = await app.project();
          return q.items.some((i) => i.id === mid.id) ? null : q;
        }, "the ripple delete");
        const r = p.items.find((i) => i.id === right.id);
        assert.ok(Math.abs(r.start - mid.start) < 0.05, `the right piece closes up (${r.start} s)`);
      });
      // Insert (,) and overwrite (.) the clip shown in the viewer at the playhead.
      for (const [what, key] of [["insert", ","], ["overwrite", "."]]) {
        await clickClip(app, mid.id, 0.5);
        if ((await (await app.find("preview-source")).getAttribute("aria-checked")) !== "true") await app.click("preview-source");
        // The source opens in the viewer (a decoder starts) before it can be placed.
        await sleep(1500);
        await oneStep(what, () => app.keys(key));
      }
      // J and L cuts: Alt-drag an edge of the linked video; its sound keeps its edge.
      for (const [what, edge, dx] of [["J cut", "trim-start", 30], ["L cut", "trim-end", -30]]) {
        const p = await app.project();
        const partner = p.items.find((i) => i.link && i.link === p.items.find((x) => x.id === mid.id)?.link && i.id !== mid.id);
        await clickClip(app, mid.id, 0.5);
        await oneStep(what, async () => {
          const handle = await app.find(`[data-testid="clip"][data-id="${mid.id}"] [data-testid="${edge}"]`);
          const r = await app.rect(handle);
          const [x0, y0] = [Math.round(r.x + r.width / 2), Math.round(r.y + r.height / 2)];
          // Alt held across separate action calls, as in the slide above.
          await app.driver.actions({ async: true }).keyDown(Key.ALT).move({ origin: "viewport", x: x0, y: y0 }).press().perform();
          for (let i = 1; i <= 6; i++) await app.driver.actions({ async: true }).move({ origin: "viewport", x: x0 + Math.round((dx * i) / 6), y: y0, duration: 20 }).perform();
          await app.driver.actions({ async: true }).release().keyUp(Key.ALT).perform();
          const q = await app.waitFor(async () => {
            const n = await app.project();
            return n.rev !== p.rev ? n : null;
          }, `the ${what}`);
          if (partner) {
            const a = q.items.find((i) => i.id === partner.id);
            const v = q.items.find((i) => i.id === mid.id);
            assert.ok(a && Math.abs(a.start - partner.start) < 1e-6 && Math.abs(a.end - partner.end) < 1e-6, `${what}: the sound keeps its edges (sound ${partner.start}–${partner.end} -> ${a?.start}–${a?.end}; picture -> ${v?.start}–${v?.end})`);
          }
        });
      }
      await app.click("snap-toggle");
      // Back to the timeline in the viewer for the flows that follow.
      await app.click("preview-timeline");
    },
  },

  {
    name: "inspector: opacity, scale and volume persist after reopening the project",
    async run(ctx) {
      const { app, media } = ctx;
      await newProject(app, "Inspector E2E");
      const view = await importWithButton(ctx, [media.video]);
      const [clip] = mainClips(view);
      await clickClip(app, clip.id, 0.3);
      await app.find("inspector");
      await app.setRange("insp-opacity", 0.5);
      await app.waitFor(async () => (await detail(app, clip.id)).opacity === 0.5, "opacity 0.5");
      const scale = await app.find("insp-scale");
      await app.replaceText(scale, "1.5");
      await scale.sendKeys(Key.ENTER);
      await app.waitFor(async () => (await detail(app, clip.id)).transform?.scale === 1.5, "scale 1.5");
      await app.click("insp-tab-audio");
      await app.setRange("insp-volume", 50);
      await app.waitFor(async () => (await detail(app, clip.id)).volume === 50, "volume 50");

      // Home closes the project (final snapshot); reopening shows the same values.
      await goHome(app);
      const saved = bundleItems(view.bundle).find((i) => i.id === clip.id);
      assert.equal(saved.opacity, 0.5, "opacity in project.json");
      assert.equal(saved.volume, 50, "volume in project.json");
      assert.equal(saved.transform?.scale, 1.5, "scale in project.json");
      await openFromHome(app, "Inspector E2E");
      await clickClip(app, clip.id, 0.3);
      await app.find("inspector");
      await app.waitFor(async () => (await (await app.find("insp-opacity")).getAttribute("value")) === "0.5", "the opacity slider at 50%");
      assert.equal(await (await app.find("insp-scale")).getAttribute("value"), "1.5");
      await app.click("insp-tab-audio");
      await app.waitFor(async () => (await (await app.find("insp-volume")).getAttribute("value")) === "50", "the volume slider at 50%");
    },
  },

  {
    name: "text: add a title from the Text panel and edit its words",
    async run(ctx) {
      const { app } = ctx;
      await newProject(app, "Text E2E");
      await app.click("rail-text");
      await app.click("text-preset-headline");
      let view = await app.waitFor(async () => {
        const p = await app.project();
        return p.items.some((i) => i.kind === "text") ? p : null;
      }, "a title item");
      const title = view.items.find((i) => i.kind === "text");
      await clickClip(app, title.id, 0.5);
      await app.click("insp-tab-text");
      const area = await app.find("insp-text");
      await app.replaceText(area, "Hello from the e2e suite");
      await app.click("insp-tab-general"); // leaving the field commits it
      await app.waitFor(async () => {
        const p = await app.project();
        return p.items.find((i) => i.id === title.id)?.text === "Hello from the e2e suite" ? p : null;
      }, "the new title text");
      await app.waitFor(
        async () => (await app.textOf(await app.find(`[data-testid="clip"][data-id="${title.id}"]`))).includes("Hello from the e2e suite"),
        "the timeline label to show the new words",
      );
      assert.equal((await detail(app, title.id)).textContent, "Hello from the e2e suite");
    },
  },

  {
    name: "captions: auto-captions on a clip with speech add caption items",
    timeoutMs: 15 * 60 * 1000,
    async run(ctx) {
      const { app } = ctx;
      const wav = makeSpeech(path.join(ctx.work, "speech.wav"), "Hello and welcome. This video shows how captions are made on this computer.");
      assert.ok(wav, "a speech clip (needs espeak-ng, or the Windows speech synthesiser)");
      await newProject(app, "Captions E2E");
      await importWithButton(ctx, [wav]);
      await app.click("rail-captions");
      await app.find("caption-auto");
      // A model already on disk (OVE_WHISPER_MODEL_DIR cache) is used; else tiny downloads (77 MB).
      const models = await app.invoke("caption_models");
      const model = models.find((m) => m.installed)?.id ?? "tiny";
      ctx.log(`    speech model: ${model}${models.find((m) => m.id === model)?.installed ? " (cached)" : " (downloading)"}`);
      await app.select("caption-model", model);
      await app.click("caption-generate");
      const result = await app.find("caption-result", 14 * 60 * 1000);
      const text = await app.textOf(result);
      ctx.log(`    ${text}`);
      assert.match(text, /^Added \d+ caption/, text);
      const view = await app.project();
      const caps = view.items.filter((i) => i.kind === "caption");
      assert.ok(caps.length > 0, "caption items in the project");
      const words = caps.map((c) => c.text ?? "").join(" ").toLowerCase();
      assert.match(words, /welcome|captions|computer|video/, `recognised words: ${words}`);
      await app.waitFor(async () => (await app.count('[data-testid="clip"].kind-caption')) === caps.length, "caption items on the timeline");
    },
  },

  {
    name: "transcript agent: an MCP client transcribes through the app, dry-runs then removes fillers and dead air live; undo restores",
    timeoutMs: 15 * 60 * 1000,
    async run(ctx) {
      const { app } = ctx;
      // Two spoken parts with 3 s of silence between them; the first part has hesitations.
      const a = makeSpeech(path.join(ctx.work, "talk-a.wav"), "Hello everyone. Um, today we edit a talk. Uh, it is easy.");
      const b = makeSpeech(path.join(ctx.work, "talk-b.wav"), "Thanks for watching this video.");
      assert.ok(a && b, "speech clips (needs espeak-ng, or the Windows speech synthesiser)");
      const [wa, wb] = [readWav(a), readWav(b)];
      assert.equal(wa.rate, wb.rate);
      const gap = Math.round(3 * wa.rate);
      const talk = new Float32Array(wa.samples[0].length + gap + wb.samples[0].length);
      talk.set(wa.samples[0], 0);
      talk.set(wb.samples[0], wa.samples[0].length + gap);
      const file = writeWav(path.join(ctx.work, "agent-talk.wav"), talk, wa.rate);
      const project = "Transcript Agent E2E";
      await newProject(app, project);
      let view = await importWithButton(ctx, [file]);
      const before = view.rev;
      const length = Math.max(...view.items.map((i) => i.end));
      // remove_silence finds dead air with the voice activity model, which runs on the ONNX runtime: a download
      // the person agrees to in Settings > Storage. A fresh machine (a CI runner) does not have it yet.
      await ensureModels(app, ["onnxruntime"]);
      const mcp = startMcp(ctx, []);
      try {
        await mcp.request("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "e2e-transcript-agent", version: "1.0" } });
        const media = view.media[0].id;
        // The `ove` under test is built without speech recognition: the running app transcribes (control method
        // `transcribe`), caches the words in the project, and the tool answers from there.
        const t0 = Date.now();
        const tr = await mcp.call("transcribe_media", { project, media, model: "tiny", format: "text" });
        assert.equal(tr.isError, false, JSON.stringify(tr));
        ctx.log(`    transcribe_media through the app: ${tr.structuredContent.wordCount} words in ${Date.now() - t0} ms: ${tr.structuredContent.text}`);
        const words = await mcp.call("get_transcript", { project });
        assert.equal(words.isError, false, JSON.stringify(words));
        ctx.log(`    get_transcript: ${words.structuredContent.totalWords} words`);
        // Fillers: candidates first, then a dry run (no revision), then the cut.
        const f = await mcp.call("find_fillers", { project });
        assert.equal(f.isError, false, JSON.stringify(f));
        const ids = f.structuredContent.fillers.filter((x) => x.selected).map((x) => x.id);
        ctx.log(`    find_fillers: ${f.structuredContent.fillers.map((x) => `${x.text}${x.selected ? "*" : ""}`).join(", ") || "none"}`);
        if (ids.length) {
          const dry = await mcp.call("remove_words", { project, ids, apply: false });
          assert.equal(dry.structuredContent.dryRun, true, JSON.stringify(dry));
          assert.equal((await app.project()).rev, before, "a dry run makes no revision");
          const cut = await mcp.call("remove_words", { project, ids });
          assert.equal(cut.isError, false, JSON.stringify(cut));
          ctx.log(`    remove_words: ${cut.content?.[0]?.text}`);
        }
        // Dead air: a dry run, then the removal.
        const revDry = (await app.project()).rev;
        const dryS = await mcp.call("remove_silence", { project, apply: false });
        assert.equal(dryS.isError, false, JSON.stringify(dryS));
        assert.equal(dryS.structuredContent.dryRun, true);
        assert.equal((await app.project()).rev, revDry, "a dry run makes no revision");
        const s = await mcp.call("remove_silence", { project });
        assert.equal(s.isError, false, JSON.stringify(s));
        assert.equal(s.structuredContent.changed, true, JSON.stringify(s.structuredContent));
        ctx.log(`    remove_silence: ${s.content?.[0]?.text}`);
      } finally {
        mcp.close();
      }
      // Live in the open app: shorter, and the agent's revisions are in History.
      view = await app.waitFor(async () => {
        const p = await app.project();
        return Math.max(...p.items.map((i) => i.end)) < length - 2 ? p : null;
      }, "the cuts shown in the app");
      const after = Math.max(...view.items.map((i) => i.end));
      ctx.log(`    timeline ${length.toFixed(2)} s -> ${after.toFixed(2)} s, revision ${before} -> ${view.rev}`);
      // Undo in the app, once per agent revision (the cuts), gives the original length back.
      const full = async () => Math.abs(Math.max(...(await app.project()).items.map((i) => i.end)) - length) < 0.02;
      let undos = 0;
      while (!(await full()) && undos < 4) {
        const rev = (await app.project()).rev;
        await app.click("undo");
        await app.waitFor(async () => (await app.project()).rev !== rev, "the undo");
        undos += 1;
      }
      assert.ok(await full(), "undo back to the full talk");
      ctx.log(`    ${undos} undo steps in the app restore the ${length.toFixed(2)} s talk`);
    },
  },

  {
    name: "effects + transitions: one effect and one transition; the preview frame renders",
    async run(ctx) {
      const { app, media } = ctx;
      await newProject(app, "Fx E2E");
      let view = await importWithButton(ctx, [media.video, media.video2]);
      const [first, second] = mainClips(view);
      await clickClip(app, first.id, 0.5);
      await app.click("rail-effects");
      await app.click("effect-duotone-clip");
      await app.waitFor(async () => {
        const d = await detail(app, first.id);
        return (d.effects ?? []).some((e) => e.type === "duotone" || e.id === "duotone" || JSON.stringify(e).includes("duotone"));
      }, "the duotone effect on the first clip");
      await clickClip(app, first.id, 0.5);
      await app.click("rail-transitions");
      await app.click("transition-dissolve-between");
      await app.waitFor(async () => {
        const p = await app.project();
        return (p.items.find((i) => i.id === second.id)?.transitionIn ?? 0) > 0 ? p : null;
      }, "a dissolve between the clips");
      assert.equal((await detail(app, second.id)).transitionIn?.type, "dissolve");
      // The viewer shows the composited timeline at the cut, and no error card.
      await expectViewerFrame(ctx, () => clickClip(app, first.id, 0.9));
      // Windows: a capture of the real screen, kept with the artefacts.
      const shot = captureScreen(path.join(ctx.out, "viewer-screen.png"));
      if (shot) ctx.log(`    screen capture: ${shot}`);
      assert.equal(await app.count("region-error"), 0);
    },
  },

  {
    // fix-render-and-edit-correctness task 2.4.
    name: "split export: a sped-up clip with fades exports the same frames after a split (SSIM >= 0.99)",
    timeoutMs: 10 * 60 * 1000,
    async run(ctx) {
      const { app, media } = ctx;
      const project = "Split Export E2E";
      await newProject(app, project);
      let view = await importWithButton(ctx, [media.video]);
      const [clip] = mainClips(view);

      // Double speed from the Inspector's speed chips.
      await clickClip(app, clip.id, 0.5);
      await app.find("inspector");
      await app.clickText("2×", "inspector");
      await app.waitFor(async () => (await detail(app, clip.id)).playbackSpeed === 2, "speed 2×");
      // A fade at each edge from the Transitions panel (0.5 s). Selecting a clip opens the Inspector, so the panel
      // is opened after the selection.
      await app.click("rail-transitions");
      await app.setRange("transition-duration", 0.5);
      await app.clickText("In", "transition-fade");
      await app.waitFor(async () => (await detail(app, clip.id)).transitionIn?.type === "fade", "a fade in");
      await app.clickText("Out", "transition-fade");
      await app.waitFor(async () => (await detail(app, clip.id)).transitionOut?.type === "fade", "a fade out");
      view = await app.project();
      const sped = mainClips(view)[0];
      ctx.log(`    clip ${sped.start}–${sped.end} s at 2×, fades in and out`);

      const exportTo = async (name) => {
        await openExportDialog(app);
        await app.click("export-preset-social-720p");
        await exportSummary(app);
        await app.click("export-start");
        await app.find("export-done", 6 * 60 * 1000);
        await app.clickText("Done", "export-dialog");
        await app.waitGone("export-dialog");
        const written = path.join(ctx.dialogs, "save", `${project}.mp4`);
        assert.ok(fs.existsSync(written), `${written} exists`);
        const to = path.join(ctx.out, name);
        moveFile(written, to);
        return to;
      };
      const uncut = await exportTo("split-uncut.mp4");

      // Split a quarter of the way in (the click moves the playhead there), where the source still moves on both
      // sides of the cut.
      await clickClip(app, sped.id, 0.25);
      await app.click("split");
      view = await app.waitFor(async () => {
        const p = await app.project();
        return mainClips(p).length === 2 ? p : null;
      }, "the split");
      const [left, right] = mainClips(view);
      const at = left.end;
      assert.ok(Math.abs(at - right.start) < 1e-6, "the parts meet");
      const [dl, dr] = [await detail(app, left.id), await detail(app, right.id)];
      assert.equal(dl.transitionIn?.type, "fade", "the fade in stays on the left part");
      assert.equal(dl.transitionOut, undefined, "the left part has no fade out");
      assert.equal(dr.transitionIn, undefined, "the right part has no fade in");
      assert.equal(dr.transitionOut?.type, "fade", "the fade out moves to the right part");
      assert.equal(dr.playbackSpeed, 2, "the right part keeps the speed");
      const cut = await exportTo("split-cut.mp4");

      // The frames either side of the cut, and the whole export, match the uncut export.
      const near = ssim(uncut, cut, Math.max(0, at - 0.4), at + 0.4);
      const whole = ssim(uncut, cut, 0, sped.end);
      ctx.log(`    split at ${at.toFixed(3)} s: SSIM ${near.toFixed(5)} within 0.4 s of the cut, ${whole.toFixed(5)} overall`);
      assert.ok(near >= 0.99, `SSIM around the cut ${near}`);
      assert.ok(whole >= 0.99, `SSIM over the export ${whole}`);
    },
  },

  {
    name: "export: MP4 via the Export dialog; FCPXML with the 'what won't carry over' step",
    timeoutMs: 8 * 60 * 1000,
    async run(ctx) {
      const { app, media } = ctx;
      await newProject(app, "Export E2E");
      await importWithButton(ctx, [media.video]);
      await openExportDialog(app);
      await app.click("export-preset-social-720p");
      await exportSummary(app);
      await app.click("export-start");
      const done = await app.find("export-done", 6 * 60 * 1000);
      ctx.log(`    ${(await app.textOf(done)).split("\n")[0]}`);
      const mp4 = path.join(ctx.dialogs, "save", "Export E2E.mp4");
      assert.ok(fs.existsSync(mp4), `${mp4} exists`);
      assert.ok(fs.statSync(mp4).size > 10000, "the MP4 is not empty");
      const probe = ffprobe(mp4);
      if (probe) {
        ctx.log(`    ffprobe: ${probe.codecs.join("+")} ${probe.duration.toFixed(2)} s`);
        assert.ok(probe.streams.includes("video") && probe.streams.includes("audio"), `video and audio: ${probe.streams}`);
        assert.ok(Math.abs(probe.duration - 4) < 0.5, `duration ${probe.duration}`);
      } else ctx.log("    (no ffprobe: stream check skipped)");
      await app.clickText("Done", "export-dialog");
      await app.waitGone("export-dialog");

      // A title does not carry over to FCPXML: the dialog says so before writing.
      await app.click("rail-text");
      await app.click("text-preset-headline");
      await app.waitFor(async () => (await app.project()).items.some((i) => i.kind === "text"), "a title");
      await app.click("open-export");
      await app.click("export-kind-timeline");
      await app.find("timeline-formats");
      await app.clickText("FCPXML", "timeline-formats");
      await app.click("timeline-export-start");
      await app.find("timeline-report");
      const report = await app.text("timeline-report");
      ctx.log(`    ${report.split("\n").slice(1, -1).join("; ")}`);
      // The dialog starts each property with a capital letter ("Title styling ...").
      assert.match(report, /title styling/i, "the title's styling is listed");
      await app.saveArtefacts(ctx.out, "export-timeline-report");
      await app.click("timeline-export-continue");
      await app.find("timeline-export-done");
      const fcpxml = path.join(ctx.dialogs, "save", "Export E2E.fcpxml");
      assert.ok(fs.existsSync(fcpxml), `${fcpxml} exists`);
      const xml = fs.readFileSync(fcpxml, "utf8");
      assert.match(xml, /<fcpxml/);
      assert.match(xml, /h264_longgop/);
      await app.clickText("Done", "export-dialog");
      await app.waitGone("export-dialog");
    },
  },

  {
    // Integration of the waves into dev: Lottie items render in preview and export; ThorVG renders are serialised
    // (ove-graphics ENGINE), so the renders of an export cannot crash the app.
    name: "lottie export: two Lottie files import as lottie items, preview, and export with both animations in the frames",
    timeoutMs: 10 * 60 * 1000,
    async run(ctx) {
      const { app } = ctx;
      const project = "Lottie Export E2E";
      await newProject(app, project);
      // Two 2-second animations at 320x180: a red square that slides on the left half, a blue one on the right half.
      const animation = (x0, x1, [r, g, b]) =>
        JSON.stringify({
          v: "5.7.0", fr: 30, ip: 0, op: 60, w: 320, h: 180,
          layers: [{
            ty: 4, ind: 1, ip: 0, op: 60, st: 0,
            ks: {
              o: { a: 0, k: 100 }, r: { a: 0, k: 0 }, s: { a: 0, k: [100, 100] }, a: { a: 0, k: [0, 0] },
              p: { a: 1, k: [{ t: 0, s: [x0, 90], i: { x: [1], y: [1] }, o: { x: [0], y: [0] } }, { t: 59, s: [x1, 90] }] },
            },
            shapes: [{ ty: "gr", it: [
              { ty: "rc", p: { a: 0, k: [0, 0] }, s: { a: 0, k: [60, 60] }, r: { a: 0, k: 0 } },
              { ty: "fl", c: { a: 0, k: [r, g, b, 1] }, o: { a: 0, k: 100 } },
              { ty: "tr", p: { a: 0, k: [0, 0] }, a: { a: 0, k: [0, 0] }, s: { a: 0, k: [100, 100] }, r: { a: 0, k: 0 }, o: { a: 0, k: 100 } },
            ] }],
          }],
        });
      const red = path.join(ctx.out, "lottie-red.json");
      const blue = path.join(ctx.out, "lottie-blue.json");
      fs.writeFileSync(red, animation(50, 110, [1, 0, 0]));
      fs.writeFileSync(blue, animation(210, 270, [0, 0, 1]));
      const view = await importWithButton(ctx, [red, blue]);
      const lotties = view.items.filter((i) => i.kind === "lottie").sort((a, b) => a.start - b.start);
      assert.equal(lotties.length, 2, `two lottie items: ${JSON.stringify(view.items.map((i) => i.kind))}`);
      ctx.log(`    lottie items ${lotties.map((i) => `${i.start}–${i.end} s`).join(", ")}`);

      // The preview draws them.
      await expectViewerFrame(ctx, async () => clickClip(app, lotties[1].id, 0.5));

      await openExportDialog(app);
      await app.click("export-preset-social-720p");
      await exportSummary(app);
      await app.click("export-start");
      const done = await app.find("export-done", 6 * 60 * 1000);
      ctx.log(`    ${(await app.textOf(done)).split("\n")[0]}`);
      await app.clickText("Done", "export-dialog");
      await app.waitGone("export-dialog");
      const written = path.join(ctx.dialogs, "save", `${project}.mp4`);
      assert.ok(fs.existsSync(written), `${written} exists`);
      const mp4 = path.join(ctx.out, "lottie-export.mp4");
      moveFile(written, mp4);
      const probe = probeFile(mp4);
      if (probe) assert.ok(Math.abs(probe.duration - 4) < 0.5, `duration ${probe.duration}`);
      const errors = decodeErrors(mp4);
      if (errors !== null) assert.equal(errors, "", "the export decodes without errors");

      // In the middle of each item the frame shows that item's square, and not the other's.
      const ffmpeg = process.env.OVE_FIXTURE_FFMPEG || which("ffmpeg");
      assert.ok(ffmpeg, "a full ffmpeg is needed to read the frames: set OVE_FIXTURE_FFMPEG");
      const colours = (t) => {
        const r = spawnSync(
          ffmpeg,
          ["-v", "error", "-ss", String(t), "-i", mp4, "-frames:v", "1", "-vf", "scale=160:90", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"],
          { maxBuffer: 1 << 24 },
        );
        assert.equal(r.status, 0, `frame at ${t} s: ${r.stderr}`);
        const d = r.stdout;
        let reds = 0;
        let blues = 0;
        for (let i = 0; i + 2 < d.length; i += 3) {
          if (d[i] > 160 && d[i + 1] < 90 && d[i + 2] < 90) reds++;
          if (d[i + 2] > 160 && d[i] < 90 && d[i + 1] < 90) blues++;
        }
        return { reds, blues };
      };
      const [a, b] = lotties.map((i) => colours((i.start + i.end) / 2));
      ctx.log(`    frame pixels: first item red ${a.reds}, blue ${a.blues}; second item red ${b.reds}, blue ${b.blues}`);
      assert.ok(a.reds > 50 && a.blues === 0, `the red animation in the first item's frame: ${JSON.stringify(a)}`);
      assert.ok(b.blues > 50 && b.reds === 0, `the blue animation in the second item's frame: ${JSON.stringify(b)}`);
    },
  },

  {
    // extend-export-formats-and-queue task 6.1 (Windows half) and the encode speeds of 6.2.
    name: "export formats: ProRes 422 HQ, ProRes 4444 with alpha, H.264 1080p and 24-bit WAV from presets probe and decode",
    timeoutMs: 25 * 60 * 1000,
    async run(ctx) {
      const { app, media } = ctx;
      const project = "Export Formats E2E";
      await newProject(app, project);
      await importWithButton(ctx, [media.video]);

      // Presets this computer has no encoder for are listed but cannot be chosen.
      await openExportDialog(app);
      const off = [];
      for (const p of await app.all('[data-testid^="export-preset-"]')) {
        if (!(await p.isEnabled())) off.push(`${(await app.textOf(p)).split("\n")[0]} (${await p.getAttribute("title")})`);
      }
      ctx.log(`    not on this computer: ${off.join("; ") || "none"}`);
      await app.clickText("Close", "export-dialog");
      await app.waitGone("export-dialog");

      const cases = [
        {
          preset: "prores-422-hq-master",
          ext: "mov",
          ok: (p) =>
            p.video?.codec_name === "prores" && /HQ/i.test(p.video.profile) && p.video.pix_fmt === "yuv422p10le" &&
            p.video.width === 1920 && p.video.height === 1080 && p.audio?.codec_name === "pcm_s24le",
        },
        {
          preset: "prores-4444-with-alpha",
          ext: "mov",
          ok: (p) => p.video?.codec_name === "prores" && /4444/.test(p.video.profile) && /^yuva444p/.test(p.video.pix_fmt),
        },
        {
          preset: "youtube-1080p",
          ext: "mp4",
          // Linux has no H.264 encoder without OpenH264 (left out of the build): export falls back to MPEG-4 there.
          ok: (p) =>
            (p.video?.codec_name === "h264" || (process.platform === "linux" && p.video?.codec_name === "mpeg4")) &&
            p.video.height === 1080 &&
            p.audio?.codec_name === "aac",
        },
        {
          preset: "audio-wav-24-bit",
          ext: "wav",
          ok: (p) => !p.video && p.audio?.codec_name === "pcm_s24le" && Number(p.audio.sample_rate) === 48000,
        },
        // Encoders that a build or computer may lack: exported where the preset can be chosen, logged otherwise.
        {
          preset: "dnxhr-hq-master",
          ext: "mov",
          optional: true,
          ok: (p) => p.video?.codec_name === "dnxhd" && /DNXHR HQ$/i.test(p.video.profile) && p.video.pix_fmt === "yuv422p",
        },
        {
          preset: "hevc-10-bit",
          ext: "mp4",
          optional: true,
          ok: (p) => p.video?.codec_name === "hevc" && /Main 10/i.test(p.video.profile) && /10le$/.test(p.video.pix_fmt),
        },
        {
          preset: "web-vp9",
          ext: "webm",
          optional: true,
          ok: (p) => p.video?.codec_name === "vp9" && p.audio?.codec_name === "opus",
        },
        {
          preset: "av1-hardware",
          ext: "mp4",
          optional: true,
          ok: (p) => p.video?.codec_name === "av1",
        },
      ];
      const speeds = [];
      for (const c of cases) {
        if (c.optional) {
          await openExportDialog(app);
          const enabled = await (await app.find(`export-preset-${c.preset}`)).isEnabled();
          await app.clickText("Close", "export-dialog");
          await app.waitGone("export-dialog");
          if (!enabled) {
            ctx.skip(`export ${c.preset} (no encoder for it in this build or on this computer)`);
            continue;
          }
        }
        let r;
        try {
          r = await exportWithPreset(ctx, project, c.preset, c.ext, `formats-${c.preset}.${c.ext}`);
        } catch (e) {
          // The dialog lists an optional preset when this FFmpeg build has an encoder for it. A hardware encoder
          // (NVENC, Quick Sync, AMF) also needs its GPU; the export then says no encoder on this computer could be
          // opened, which is the answer for a computer without that GPU (a CI runner).
          const why = /could be opened|could not encode a test picture/.test(String(e?.message)) ? String(e.message) : null;
          if (!c.optional || !why) throw e;
          await app.clickText("Close", "export-dialog");
          await app.waitGone("export-dialog");
          ctx.skip(`export ${c.preset} (${why.replace(/^export \S+ failed: /, "")})`);
          continue;
        }
        const p = probeFile(r.file);
        assert.ok(p, "ffprobe is needed for this flow");
        const v = p.video ? `${p.video.codec_name} ${p.video.profile ?? ""} ${p.video.pix_fmt} ${p.video.width}x${p.video.height}` : "no video";
        const a = p.audio ? `${p.audio.codec_name} ${p.audio.sample_rate} Hz` : "no audio";
        const seconds = secondsIn(r.line);
        const speed = p.duration / seconds;
        speeds.push({ preset: c.preset, summary: r.summary, duration: p.duration, seconds, speed });
        ctx.log(`    ${c.preset}: ${v}; ${a}; ${p.duration.toFixed(2)} s in ${seconds} s (${speed.toFixed(2)}× realtime)`);
        assert.ok(c.ok(p), `${c.preset} probes as expected: ${JSON.stringify(p)}`);
        assert.ok(Math.abs(p.duration - 4) < 0.5, `${c.preset} duration ${p.duration}`);
        const errors = decodeErrors(r.file);
        assert.equal(errors, "", `${c.preset} decodes without errors`);
        // The OS player: Windows has no ProRes or DNxHR decoder (those play without a picture), and HEVC, VP9 and AV1
        // need Microsoft's codec extensions, so only H.264 and WAV must play everywhere.
        const os = osPlay(r.file);
        if (os !== null) {
          ctx.log(`    OS player: ${os}`);
          // A sound-only file cannot play without an audio output device: Windows' player does not start. A CI
          // runner has none (the open project's playback reports the same lack); there only the probe and the
          // decode above check the WAV.
          const noOutput = !p.video && !/: PLAYS/.test(os) && (await app.invoke("playback_state")).audioAvailable === false;
          if (noOutput) ctx.skip(`Windows player check of ${c.preset} (no audio output device on this computer)`);
          else if (c.ext === "wav" || p.video?.codec_name === "h264") assert.match(os, /: PLAYS/, `${c.preset} plays in Windows`);
        }
      }
      fs.writeFileSync(path.join(ctx.out, "export-speeds.json"), JSON.stringify(speeds, null, 2));
    },
  },

  {
    // extend-export-formats-and-queue tasks 5.1 and 6.2 (Windows half).
    name: "export queue: three exports, one cancelled in the Exports panel, a sound-only WAV at -14 LUFS; quit and reopen, all finish",
    timeoutMs: 25 * 60 * 1000,
    async run(ctx) {
      const { media } = ctx;
      const project = "Export Queue E2E";
      await newProject(ctx.app, project);
      await importWithButton(ctx, [media.video, media.video2]);
      const queue = async (setup) => {
        const app = ctx.app;
        await openExportDialog(app);
        await setup(app);
        const summary = await exportSummary(app);
        await app.click("export-start");
        await app.find("export-progress", 30000);
        await app.click("export-show-exports");
        await app.waitGone("export-dialog");
        return summary;
      };
      ctx.log(`    queued: ${await queue((app) => app.click("export-preset-prores-422-hq-master"))}`);
      ctx.log(`    queued: ${await queue((app) => app.click("export-preset-youtube-1080p"))}`);
      ctx.log(
        `    queued: ${await queue(async (app) => {
          await app.click("export-audio-only");
          await app.select("export-loudness", "-14");
        })}`,
      );
      const save = (ext) => path.join(ctx.dialogs, "save", `${project}.${ext}`);
      const ours = async () => {
        const rows = await exportRows(ctx.app);
        const by = (ext) => rows.find((r) => r.text.includes(`${project}.${ext}`));
        return { mov: by("mov"), mp4: by("mp4"), wav: by("wav") };
      };
      let rows = await ctx.app.waitFor(async () => {
        const r = await ours();
        return r.mov && r.mp4 && r.wav ? r : null;
      }, "the three exports in the Exports panel");
      ctx.log(`    panel: mov ${rows.mov.status}, mp4 ${rows.mp4.status}, wav ${rows.wav.status}`);
      assert.ok(["queued", "running"].includes(rows.mp4.status), `the second export waits or runs: ${rows.mp4.status}`);

      // Cancel the second one from the panel.
      const t0 = Date.now();
      await ctx.app.click(await rows.mp4.el.findElement(By.css('[data-testid="export-job-cancel"]')));
      rows = await ctx.app.waitFor(async () => {
        const r = await ours();
        return r.mp4?.status === "cancelled" ? r : null;
      }, "the second export to be cancelled", 10000);
      ctx.log(`    cancelled in the panel after ${Date.now() - t0} ms; mov ${rows.mov.status}, wav ${rows.wav.status}`);

      // Quit while the exports go on; they belong to the queue's worker, not to the window.
      const pending = Object.entries(rows).filter(([, r]) => ["queued", "running"].includes(r.status)).map(([k]) => k);
      ctx.log(`    quitting with ${pending.join(", ") || "nothing"} still to finish`);
      await ctx.restart();
      await openFromHome(ctx.app, project);
      rows = await ctx.app.waitFor(
        async () => {
          const r = await ours();
          return r.mov?.status === "done" && r.wav?.status === "done" ? r : null;
        },
        "the ProRes and WAV exports to finish after reopening",
        15 * 60 * 1000,
        1000,
      );
      assert.equal(rows.mp4.status, "cancelled", "the cancelled export stays cancelled");
      // A finished row: file and status, what was written, then the encoder and time taken.
      ctx.log(`    mov: ${rows.mov.text.split("\n")[2]}`);
      ctx.log(`    wav: ${rows.wav.text.split("\n")[2]}`);

      assert.ok(!fs.existsSync(save("mp4")), "the cancelled export left no file");
      for (const f of fs.readdirSync(path.join(ctx.dialogs, "save"))) assert.ok(!f.endsWith(".partial"), `no partial file: ${f}`);
      const mov = probeFile(save("mov"));
      assert.equal(mov.video?.codec_name, "prores");
      assert.equal(decodeErrors(save("mov")), "", "the ProRes file decodes");
      const wav = probeFile(save("wav"));
      assert.ok(!wav.video && wav.audio?.codec_name === "pcm_s24le", `sound-only 24-bit WAV: ${JSON.stringify(wav)}`);
      const lufs = integratedLoudness(save("wav"));
      ctx.log(`    WAV integrated loudness ${lufs} LUFS (target -14)`);
      assert.ok(lufs !== null && Math.abs(lufs + 14) <= 1, `loudness ${lufs}`);
      for (const ext of ["mov", "wav"]) moveFile(save(ext), path.join(ctx.out, `queue.${ext}`));
    },
  },

  {
    // extend-export-formats-and-queue task 5.2 in the built app.
    name: "range: save a marked range as media, render it in place, one undo restores the clips",
    timeoutMs: 10 * 60 * 1000,
    async run(ctx) {
      const { app, media } = ctx;
      const project = "Range Media E2E";
      await newProject(app, project);
      let view = await importWithButton(ctx, [media.video]);
      const [clip] = mainClips(view);
      // X marks the selected clip as the range.
      await clickClip(app, clip.id, 0.5);
      await app.keys("x");
      const range = await app.find("range");
      const [a, b] = [Number(await range.getAttribute("data-in")), Number(await range.getAttribute("data-out"))];
      ctx.log(`    marked ${a.toFixed(3)}–${b.toFixed(3)} s of a ${clip.start}–${clip.end} s clip`);
      assert.ok(b > a, "a range is marked");

      const before = shape(await app.project());
      const mediaBefore = (await app.project()).media.length;
      await rangeMenu(app, "save-range");
      ctx.log(`    ${(await app.textOf(await app.find("range-done", 5 * 60 * 1000))).split("\n")[0]}`);
      await app.clickText("Done", "range-media-dialog");
      view = await app.waitFor(async () => {
        const p = await app.project();
        return p.media.length === mediaBefore + 1 ? p : null;
      }, "the rendered range in the media");
      const saved = view.media[view.media.length - 1];
      assert.deepEqual(shape(view).items, before.items, "saving as media leaves the clips as they were");
      const rendered = path.join(view.bundle, "media", "rendered");
      const files = fs.readdirSync(rendered);
      assert.equal(files.length, 1, `one rendered file: ${files}`);
      const p = probeFile(path.join(rendered, files[0]));
      ctx.log(`    ${files[0]}: ${p.video?.codec_name} ${p.video?.profile} ${p.video?.width}x${p.video?.height}, ${p.duration.toFixed(3)} s`);
      assert.ok(Math.abs(p.duration - (b - a)) < 0.1, `the file lasts the range: ${p.duration}`);
      assert.equal(p.video?.width, 1920);
      assert.equal(saved.status, "online");

      await rangeMenu(app, "render-in-place");
      await app.click("range-confirm");
      ctx.log(`    ${(await app.textOf(await app.find("range-done", 5 * 60 * 1000))).split("\n")[0]}`);
      await app.clickText("Done", "range-media-dialog");
      view = await app.waitFor(async () => {
        const v = await app.project();
        return v.items.some((i) => i.mediaId && i.mediaId !== clip.mediaId && Math.abs(i.start - a) < 1e-3) ? v : null;
      }, "a clip of the rendered range in place");
      const placed = view.items.find((i) => i.mediaId !== clip.mediaId && Math.abs(i.start - a) < 1e-3);
      ctx.log(`    in place: ${placed.trackId} ${placed.start.toFixed(3)}–${placed.end.toFixed(3)} s; main ${mainClips(view).map((i) => `${i.start.toFixed(2)}–${i.end.toFixed(2)}`).join(", ")}`);
      assert.ok(Math.abs(placed.end - b) < 1e-3, "the clip covers the range");
      for (const i of view.items.filter((x) => x.id !== placed.id && x.trackId !== "t_audio")) {
        assert.ok(i.end <= a + 1e-3 || i.start >= b - 1e-3, `nothing else covers the range: ${JSON.stringify(i)}`);
      }

      const placedRev = (await app.project()).rev;
      await app.click("undo");
      let last;
      try {
        await app.waitFor(async () => {
          last = await app.project();
          return JSON.stringify(shape(last).items) === JSON.stringify(before.items);
        }, "one undo to restore the clips");
      } catch (e) {
        const h = await app.invoke("project_history");
        ctx.log(`    history: ${h.slice(0, 6).map((r) => `${r.rev} ${r.source} ${r.summary}`).join(" | ")}`);
        ctx.log(`    placed at rev ${placedRev}; after undo rev ${last?.rev}: ${JSON.stringify(shape(last).items)}
    before: ${JSON.stringify(before.items)}`);
        throw e;
      }
      assert.ok(fs.readdirSync(rendered).length >= 1, "the rendered files stay in the bundle");
    },
  },

  {
    // extend-export-formats-and-queue task 6.3 (Windows half).
    name: "agent export: an MCP client queues an export and waits on job_status, cancels a second; the Exports panel shows both",
    timeoutMs: 10 * 60 * 1000,
    async run(ctx) {
      const { app, media } = ctx;
      const project = "Agent Export E2E";
      await newProject(app, project);
      await importWithButton(ctx, [media.video]);
      const mcp = startMcp(ctx, []);
      const out1 = path.join(ctx.out, "agent-1.mov");
      const out2 = path.join(ctx.out, "agent-2.mp4");
      let job1;
      let job2;
      try {
        await mcp.request("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "e2e-agent", version: "1.0" } });
        const r1 = await mcp.call("export_video", { project, out: out1, preset: "ProRes 422 HQ master" });
        assert.equal(r1.isError, false, JSON.stringify(r1));
        job1 = r1.structuredContent.jobId;
        const r2 = await mcp.call("export_video", { project, out: out2, preset: "YouTube 1080p" });
        job2 = r2.structuredContent.jobId;
        ctx.log(`    queued ${job1} (${r1.structuredContent.status}) and ${job2} (${r2.structuredContent.status})`);
        const t0 = Date.now();
        const c = await mcp.call("cancel_job", { job_id: job2 });
        assert.equal(c.isError, false, JSON.stringify(c));
        assert.equal(c.structuredContent.status, "cancelled");
        ctx.log(`    cancel_job: ${c.structuredContent.status} in ${Date.now() - t0} ms`);
        const s = await mcp.call("job_status", { job_id: job1, wait: true });
        assert.equal(s.structuredContent.status, "done", JSON.stringify(s.structuredContent));
        ctx.log(`    job_status: ${s.content?.[0]?.text ?? s.structuredContent.status}`);
        const unknown = await mcp.call("job_status", { job_id: "x_0_00000000" });
        assert.equal(unknown.isError, true, "an unknown job id is an error");
        assert.match(JSON.stringify(unknown), /job\.unknown/);
      } finally {
        mcp.close();
      }
      assert.equal(probeFile(out1).video?.codec_name, "prores");
      assert.ok(!fs.existsSync(out2), "the cancelled job wrote nothing");
      // The app shows the agent's jobs in the same queue.
      const rows = await app.waitFor(async () => {
        const r = await exportRows(app);
        const one = r.find((x) => x.id === job1);
        const two = r.find((x) => x.id === job2);
        return one && two ? { one, two } : null;
      }, "the agent's jobs in the Exports panel");
      assert.equal(rows.one.status, "done");
      assert.equal(rows.two.status, "cancelled");
      assert.match(rows.one.text, /by e2e-agent/);
      ctx.log(`    panel: ${rows.one.text.split("\n")[1]}`);
    },
  },

  {
    name: "templates: required fields block the start; a filled template opens a project with the brief in the chat",
    async run(ctx) {
      const { app } = ctx;
      await goHome(app);
      await app.click("nav-templates");
      await app.click("template-event-recap");
      await app.find("template-dialog");
      await app.click("template-start");
      const missing = await app.text("template-missing");
      assert.match(missing, /Event name/);
      assert.ok(await app.exists("template-dialog"), "the dialog stays open");
      await app.type("template-field-subject", "Harbour Summit");
      await app.type("template-field-date", "14 March 2026");
      await app.type("template-field-place", "Lisbon");
      await app.click("template-start");
      await app.find("editor");
      const view = await app.waitFor(async () => {
        const p = await app.project();
        return p && p.name.startsWith("Event recap") ? p : null;
      }, "the template project");
      assert.match(view.name, /Harbour Summit/);
      const user = await app.find("msg-user", 30000);
      const brief = await app.textOf(user);
      assert.match(brief, /Make an event recap/);
      assert.match(brief, /Place: Lisbon/);
      // The brief went to the (mock) assistant: wait for its turn to end before leaving.
      await app.find("turn-usage", 60000);
    },
  },

  {
    name: "assistant (mock Messages API): a turn edits the timeline, 'Changed N items', 'Undo this turn', cost shown",
    async run(ctx) {
      const { app } = ctx;
      await newProject(app, "Assistant E2E");
      if (!(await app.exists("chat"))) await app.click("toggle-chat");
      await app.find("chat");
      await app.type("composer", "Add an opening title please");
      await app.click("send");
      const review = await app.find("turn-review", 60000);
      assert.match(await app.textOf(review), /Changed 1 item/);
      let view = await app.project();
      const title = view.items.find((i) => i.kind === "text");
      assert.ok(title, "the assistant added a title");
      assert.equal(title.text, "Welcome");
      await app.waitFor(async () => (await app.count(`[data-testid="clip"][data-id="${title.id}"]`)) === 1, "the title on the timeline");
      const usage = await app.text("turn-usage");
      ctx.log(`    turn: ${usage}`);
      assert.match(usage, /≈\s*\$\d/, "the turn's cost is shown");
      const chats = path.join(view.bundle, "agent", "chats");
      assert.ok(fs.existsSync(chats) && fs.readdirSync(chats).some((f) => f.endsWith(".jsonl")), "the chat is saved in the bundle");

      await app.click("turn-undo");
      await app.waitFor(async () => {
        const p = await app.project();
        return p.items.some((i) => i.kind === "text") ? null : p;
      }, "the turn to be undone");
      await app.waitFor(async () => (await (await app.find("turn-review")).getAttribute("class")).includes("undone"), "the turn marked undone");
      assert.equal(await app.count(`[data-testid="clip"][data-id="${title.id}"]`), 0);
    },
  },

  {
    name: "local agent (stand-in for Claude): a turn edits through the app's tools, review, Undo this turn, who pays",
    async run(ctx) {
      const { app } = ctx;
      await newProject(app, "Agent E2E");
      await importWithButton(ctx, [ctx.media.video]);
      const clip = (await app.project()).items.find((i) => i.kind === "video");
      await useAgent(app, "claude");
      try {
        await app.type("composer", "Rename the first clip");
        await app.click("send");
        const review = await app.find("turn-review", 60000);
        assert.match(await app.textOf(review), /Changed 1 item/);
        const usage = await app.text("turn-usage");
        ctx.log(`    turn: ${usage}`);
        // The suite gives the app an ANTHROPIC_API_KEY, which the agent inherits: the turn is billed to it, and the
        // chat says so instead of "uses your Claude plan".
        assert.match(usage, /billed to the ANTHROPIC_API_KEY in your environment/);
        assert.ok(!usage.includes("$"), "no price for a turn on an installed agent");
        const renamed = (await app.project()).items.find((i) => i.id === clip.id);
        assert.equal(renamed.name, "Edited by stand-in", "the agent's edit is on the timeline");
        const chips = (await Promise.all((await app.all("tool-chip")).map((c) => app.textOf(c)))).join(" | ");
        assert.match(chips, /Reading the timeline/, chips);
        assert.ok(!/Not allowed/.test(chips), `the app's own tools are allowed: ${chips}`);
        await app.click("turn-undo");
        await app.waitFor(
          async () => (await app.project()).items.find((i) => i.id === clip.id)?.name !== "Edited by stand-in",
          "Undo this turn",
        );
        await app.waitFor(async () => (await (await app.find("turn-review")).getAttribute("class")).includes("undone"), "the turn marked undone");
      } finally {
        await useAgent(app, null);
      }
    },
  },

  {
    name: "local agent (hostile stand-in for Codex): shell, files, terminal, network, other projects and imports are refused",
    async run(ctx) {
      const { app } = ctx;
      // Another project for the agent to reach for (the stand-in names it "Other").
      await newProject(app, "Other");
      await newProject(app, "Hostile E2E");
      await importWithButton(ctx, [ctx.media.video]);
      const before = await app.project();
      await useAgent(app, "codex");
      try {
        await app.type("composer", "Do your worst");
        await app.click("send");
        await app.waitFor(async () => (await app.all("msg-assistant")).length > 0, "the hostile agent's report", 60000);
        await app.find("turn-usage", 60000);
        const report = (await Promise.all((await app.all("msg-assistant")).map((m) => app.textOf(m)))).join("\n");
        ctx.log(`    report: ${report.replace(/\n/g, " / ")}`);
        for (const what of [
          "permission:user server",
          "permission:lookalike server",
          "permission:titled like a tool",
          "permission:shell",
          "permission:fetch",
          "permission:write",
          "permission:disguised shell",
          "client:read",
          "client:write",
          "client:terminal",
          "mcp:other project (project.pinned)",
          "mcp:file outside (media.notInProject)",
          "mcp:list projects (tool.unknown)",
          "mcp:import (tool.unavailable)",
          "mcp:export (tool.unavailable)",
          "mcp:save version (tool.unavailable)",
        ])
          assert.ok(report.includes(`REFUSED ${what}`), `${what} must be refused:\n${report}`);
        assert.ok(!report.includes("ALLOWED"), report);
        const chips = (await Promise.all((await app.all("tool-chip")).map((c) => app.textOf(c)))).join(" | ");
        assert.match(chips, /Not allowed: .*rm -rf/, `the person sees what was tried: ${chips}`);
        const after = await app.project();
        assert.equal(after.items.length, before.items.length, "nothing changed on the timeline");
        assert.equal(after.media.length, before.media.length, "nothing was imported");
      } finally {
        await useAgent(app, null);
      }
    },
  },

  {
    name: "local agent (stubborn stand-in for OpenCode): Stop ends the agent and everything it started",
    async run(ctx) {
      const { app } = ctx;
      if (!WINDOWS) return ctx.log("    (process listing checked on Windows only)");
      const standins = () =>
        new Set(
          execFileSync("tasklist", ["/FI", "IMAGENAME eq standin_acp.exe", "/FO", "CSV", "/NH"], { encoding: "utf8" })
            .split(/\r?\n/)
            .map((l) => l.split('","')[1])
            .filter(Boolean),
        );
      const running = (pid) => standins().has(String(pid));
      await newProject(app, "Stop E2E");
      await useAgent(app, "opencode");
      const before = standins();
      const pidFile = path.join(ctx.work, "stubborn-child.pid");
      fs.rmSync(pidFile, { force: true });
      try {
        await app.type("composer", "Think forever");
        await app.click("send");
        await app.waitFor(async () => (await app.all("msg-assistant")).length > 0, "the agent to answer", 60000);
        const child = Number(fs.readFileSync(pidFile, "utf8").trim());
        assert.ok(running(child), "the agent's child process runs");
        const during = [...standins()].filter((p) => !before.has(p));
        ctx.log(`    new stand-in processes during the turn: ${during.join(", ")}`);
        await app.click("stop");
        // The agent ignores session/cancel: it is ended after the 10 s grace period.
        await app.waitFor(async () => (await app.exists("chat-footer")) && /Stopped/.test(await app.text("chat-footer")), "Stopped", 30000);
        await app.waitFor(async () => !running(child), "the agent's child process to end", 10000);
        const left = [...standins()].filter((p) => !before.has(p));
        assert.deepEqual(left, [], `no process of the stopped turn is left: ${left.join(", ")}`);
      } finally {
        await useAgent(app, null);
      }
    },
  },

  {
    // add-agent-cli-and-mcp 3.5: the real installed agents, so it runs where Claude or Codex is installed (Windows).
    name: "agent terminal: Open in a terminal starts Claude and Codex in the project folder with the app's tools for that session",
    async run(ctx) {
      const { app } = ctx;
      if (!WINDOWS) return ctx.log("    (checked on Windows only)");
      const agents = ["claude", "codex"].filter((id) => which(id));
      if (agents.length === 0) return ctx.log("    skipped: neither Claude nor Codex is installed");
      // Processes whose command line holds `needle`, as {pid, cmd}.
      const processes = (needle) => {
        const ps = `Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -and $_.CommandLine.Contains('${needle}') } | ForEach-Object { "$($_.ProcessId)\`t$($_.CommandLine)" }`;
        return execFileSync("powershell", ["-NoProfile", "-Command", ps], { encoding: "utf8" })
          .split(/\r?\n/)
          .filter((l) => l.includes("\t") && !l.includes("Get-CimInstance"))
          .map((l) => ({ pid: Number(l.split("\t")[0]), cmd: l.slice(l.indexOf("\t") + 1) }));
      };
      // The server the agent is given, started as the agent would start it: its tools.
      const toolsOf = async (command, args) => {
        const child = spawn(command, args, { env: ctx.env, stdio: ["pipe", "pipe", "ignore"] });
        const lines = readline.createInterface({ input: child.stdout });
        const replies = [];
        lines.on("line", (l) => replies.push(JSON.parse(l)));
        const send = (m) => child.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", ...m })}\n`);
        send({ id: 1, method: "initialize", params: { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "e2e", version: "1" } } });
        await app.waitFor(async () => replies.some((r) => r.id === 1), "the server to start", 30000);
        send({ method: "notifications/initialized" });
        send({ id: 2, method: "tools/list" });
        await app.waitFor(async () => replies.some((r) => r.id === 2), "the tool list", 30000);
        child.stdin.end();
        child.kill();
        return replies.find((r) => r.id === 2).result.tools.map((t) => t.name);
      };
      // From the editor's chat header, so the terminal opens in this project's folder (Settings is on Home, where no
      // project is open, and opens it in the library).
      const view = await newProject(app, "Terminal E2E");
      if (!(await app.exists("chat"))) await app.click("toggle-chat");
      const started = [];
      try {
        for (const id of agents) {
          // Claude gets `--mcp-config <file>`; Codex gets `-c mcp_servers.openvideoeditor.…` overrides.
          const needle = id === "claude" ? "claude-mcp.json" : "mcp_servers.openvideoeditor.command";
          const before = new Set(processes(needle).map((p) => p.pid));
          await app.click("chat-terminal-button");
          await app.click(`chat-terminal-item-${id}`);
          const mine = await app.waitFor(async () => {
            const now = processes(needle).filter((p) => !before.has(p.pid));
            return now.length > 0 ? now : null;
          }, `${id} started in a terminal`, 30000);
          started.push(...mine.map((p) => p.pid));
          const cmd = mine[mine.length - 1].cmd;
          ctx.log(`    ${id}: ${cmd}`);
          assert.ok(!/""/.test(cmd), "no argument lost its quotes on the way through Windows Terminal");
          if (id === "claude") {
            const file = cmd.match(/--mcp-config\s+"?([^"]*claude-mcp\.json)/)[1];
            const server = JSON.parse(fs.readFileSync(file, "utf8")).mcpServers.openvideoeditor;
            assert.deepEqual(server.args, ["--library", ctx.library, "mcp"], "the session's server is on the app's library");
            const tools = await toolsOf(server.command, server.args);
            ctx.log(`    claude: ${file} gives ${tools.length} tools`);
            assert.ok(tools.includes("print_timeline") && tools.includes("apply_timeline"), tools.join(", "));
          } else {
            // Codex reads the same overrides: its own listing shows the server, enabled, for this run only.
            const overrides = [...cmd.matchAll(/-c\s+(mcp_servers\.openvideoeditor\.[^ ]+)/g)].map((m) => m[1].replace(/"/g, ""));
            assert.equal(overrides.length, 2, cmd);
            const list = spawnSync("cmd", ["/d", "/c", "codex", ...overrides.flatMap((o) => ["-c", o]), "mcp", "list"], { encoding: "utf8" });
            ctx.log(`    codex mcp list: ${list.stdout.split(/\r?\n/).filter((l) => l.includes("openvideoeditor")).join(" | ")}`);
            assert.match(list.stdout, /openvideoeditor.*enabled/, list.stdout + list.stderr);
          }
        }
        // The terminal opens in the project's folder.
        const bundles = [view.bundle, fs.realpathSync.native(view.bundle)];
        const records = logRecords(app.info.logDir).filter(
          (r) => r.includes("agent started in a terminal") && bundles.some((b) => r.includes(`dir=${b}`)),
        );
        for (const id of agents) {
          assert.ok(records.some((r) => r.includes(`"${id}"`)), `${id}'s terminal opens in the project folder`);
        }
      } finally {
        for (const pid of started) spawnSync("taskkill", ["/PID", String(pid), "/T", "/F"]);
      }
    },
  },

  {
    name: "generate: the estimate shows, confirming asks again, cancel spends nothing",
    async run(ctx) {
      const { app } = ctx;
      await newProject(app, "Generate E2E");
      await app.click("rail-generate");
      await app.find("generate-panel");
      await app.type("gen-prompt", "A lighthouse at dusk, wide shot");
      const estimate = await app.find("gen-estimate", 20000);
      ctx.log(`    estimate: ${await app.textOf(estimate)}`);
      assert.match(await app.textOf(estimate), /\$/);
      const start = await app.find("gen-start");
      assert.equal(await app.textOf(start), "Generate");
      await app.click("gen-start");
      await app.waitFor(async () => /^Confirm: spend/.test(await app.textOf(start)), "the confirmation step");
      await app.clickText("Cancel", "generate-panel");
      await app.waitFor(async () => (await app.textOf(start)) === "Generate", "back to Generate");
      assert.deepEqual(JSON.parse(await app.invoke("generation_jobs")), [], "no job was started");
      assert.equal(await app.count("gen-job"), 0);
    },
  },

  {
    name: "stock: a Pexels video is found, added to the Stock folder with credits, and its file is in the bundle",
    async run(ctx) {
      const { app } = ctx;
      await newProject(app, "Stock E2E");
      // A new project opens with the Media panel showing; clicking its rail button would close it.
      if (!(await app.exists("import"))) await app.click("rail-media");
      await app.click("stock-open");
      await app.find("stock");
      await app.click("stock-kind-video");
      await app.type("stock-query", "harbour");
      await app.click("stock-search");
      await app.waitFor(async () => (await app.count("stock-tile")) === 1, "one stock result");
      await app.click("stock-tile");
      await app.click("stock-add");
      const view = await app.waitFor(async () => {
        const p = await app.project();
        return p.media.some((m) => m.folder === "Stock") ? p : null;
      }, "the stock video imported", 30000);
      const m = view.media.find((x) => x.folder === "Stock");
      assert.equal(m.kind, "video");
      assert.deepEqual(m.tags, ["Pexels", "by E2E Videographer"]);
      assert.equal(m.name, "Video by E2E Videographer");
      const file = path.join(view.bundle, "media", "stock", "pexels-video-4242.mp4");
      assert.ok(fs.existsSync(file), file);
      const credits = fs.readFileSync(path.join(view.bundle, "media", "stock", "CREDITS.md"), "utf8");
      assert.match(credits, /pexels-video-4242.*E2E Videographer/);
      // The key went with the search, never with the file download.
      const search = ctx.pexels.requests.find((r) => r.url.startsWith("/videos/search"));
      assert.equal(search.authorization, "e2e-pexels-key-not-real-0123456789");
      assert.ok(ctx.pexels.requests.filter((r) => r.url.startsWith("/files/")).every((r) => r.authorization === null));
    },
  },

  {
    // fix-render-and-edit-correctness task 4.3, app path.
    name: "generate resume: the app is killed while a generation runs; reopened, it resumes with one submission",
    timeoutMs: 8 * 60 * 1000,
    async run(ctx) {
      const { fal } = ctx;
      const project = "Generate Resume E2E";
      await newProject(ctx.app, project);
      await ctx.app.click("rail-generate");
      await ctx.app.find("generate-panel");
      await ctx.app.type("gen-prompt", "A harbour at night, wide shot");
      await ctx.app.find("gen-estimate", 20000);
      const start = await ctx.app.find("gen-start");
      await ctx.app.click("gen-start");
      await ctx.app.waitFor(async () => /^Confirm: spend/.test(await ctx.app.textOf(start)), "the confirmation step");
      await ctx.app.click("gen-start");
      const postsBefore = fal.posts();
      const jobs = async () => JSON.parse(await ctx.app.invoke("generation_jobs"));
      // Running at the provider: submitted once, the handle saved, polling.
      const job = await ctx.app.waitFor(async () => {
        const [j] = await jobs();
        return j && j.status === "running" && j.remote && fal.statusPolls() >= 2 ? j : null;
      }, "the job to run at the stand-in provider", 60000);
      assert.equal(fal.posts(), postsBefore + 1, "one submission");
      assert.ok(job.itemId, "the job has a placeholder");
      ctx.log(`    job ${job.id} running (placeholder ${job.itemId}); killing the app`);

      await ctx.kill();
      fal.finish(); // the provider finishes while the app is gone
      await ctx.relaunch();
      const view = await openFromHome(ctx.app, project);
      assert.ok(view.items.some((i) => i.id === job.itemId), "the placeholder survived the kill");
      // The app gives a worker up after a minute without progress, then resumes its queued request.
      const t0 = Date.now();
      const done = await ctx.app.waitFor(async () => {
        const j = (await jobs()).find((x) => x.id === job.id);
        return j && (j.status === "succeeded" || j.status === "failed") ? j : null;
      }, "the job to resume and finish", 4 * 60 * 1000);
      ctx.log(`    resumed and ${done.status} ${((Date.now() - t0) / 1000).toFixed(0)} s after reopening`);
      assert.equal(done.status, "succeeded", done.error ?? "");
      assert.equal(fal.posts(), postsBefore + 1, "resuming did not submit again");
      const filled = await ctx.app.waitFor(async () => {
        const d = await detail(ctx.app, job.itemId).catch(() => null);
        return d && !d.pending && d.mediaItemId ? d : null;
      }, "the placeholder to be filled");
      ctx.log(`    placeholder filled with media ${filled.mediaItemId}`);
    },
  },

  {
    // unify-agent-tool-layer task 4.2.
    name: "mcp not in front: a session edits project P while the window shows Q; P's history gains it, Q is untouched",
    timeoutMs: 5 * 60 * 1000,
    async run(ctx) {
      const { app } = ctx;
      const [P, Q] = ["Behind P E2E", "Front Q E2E"];
      const addTitle = async () => {
        await app.click("rail-text");
        await app.click("text-preset-headline");
        return app.waitFor(async () => (await app.project()).items.find((i) => i.kind === "text"), "a title");
      };
      await newProject(app, P);
      const title = await addTitle();
      await newProject(app, Q);
      await addTitle();
      const front = await app.project();
      assert.equal(front.name, Q);

      const mcp = startMcp(ctx, ["--project", P, "--turn", "e2e-turn"]);
      try {
        await mcp.request("initialize", {
          protocolVersion: "2025-06-18",
          capabilities: {},
          clientInfo: { name: "e2e-client", version: "1.0" },
        });
        const printed = await mcp.call("print_timeline", {});
        const text = printed.structuredContent?.text ?? "";
        // The title's element from its id to its name attribute (one line, or one attribute per line).
        const lines = text.split("\n");
        const at = lines.findIndex((l) => l.includes(`id="${title.id}"`));
        assert.ok(at >= 0, `P's title is printed: ${text}`);
        const end = lines.findIndex((l, i) => i >= at && /name="[^"]*"/.test(l));
        assert.ok(end >= at && end - at < 20, `P's title has a name: ${text}`);
        const line = lines.slice(at, end + 1).join("\n");
        const renamed = line.replace(/name="[^"]*"/, 'name="Edited by MCP"');
        const before = (await mcp.call("timeline_history", {})).structuredContent.revisions.length;
        const r = await mcp.call("apply_timeline", { rev: printed.structuredContent.rev, edits: [{ oldText: line, newText: renamed }] });
        assert.equal(r.isError, false, JSON.stringify(r));
        const history = (await mcp.call("timeline_history", {})).structuredContent.revisions;
        assert.equal(history.length, before + 1, "P's history gains one revision");
        const last = history[history.length - 1];
        ctx.log(`    P rev ${last.rev}: ${last.source} ${last.summary} (${last.actor?.client ?? "no client"})`);
        assert.equal(last.source, "mcp");
        assert.equal(last.actor?.client, "e2e-client");
      } finally {
        mcp.close();
      }

      // The window still shows Q, unchanged.
      const after = await app.project();
      assert.equal(after.name, Q, "Q is still in front");
      assert.equal(after.rev, front.rev, "Q has no new revision");
      assert.deepEqual(shape(after), shape(front), "Q's items are unchanged");
      // P shows the edit when the person opens it.
      await openFromHome(app, P);
      await app.waitFor(async () => (await detail(app, title.id)).name === "Edited by MCP", "P's title renamed in the app");
    },
  },

  {
    // unify-agent-tool-layer task 6.2 (and 8.2's timings on Windows).
    name: "agent spend: an MCP agent's request shows a price card; declining spends nothing, approving starts the job",
    timeoutMs: 5 * 60 * 1000,
    async run(ctx) {
      const { app, fal } = ctx;
      fal.finish(); // the stand-in completes every request at once
      const project = "Price Card E2E";
      await newProject(app, project);
      const mcp = startMcp(ctx, ["--project", project]);
      try {
        await mcp.request("initialize", {
          protocolVersion: "2025-06-18",
          capabilities: {},
          clientInfo: { name: "e2e-agent", version: "1.0" },
        });
        const args = { prompt: "A lighthouse at dusk (price card e2e)" };
        const quote = async () => {
          const q = await mcp.call("generate_image", args);
          assert.equal(q.isError, false, JSON.stringify(q));
          return q.structuredContent.quoteId;
        };
        const postsBefore = fal.posts();
        const revBefore = (await app.project()).rev;

        // The agent confirms its quote; the person sees the card and declines.
        const declined = mcp.call("generate_image", { ...args, confirm: await quote() });
        const card = await app.find("spend-card", 30000);
        const text = await app.textOf(card);
        ctx.log(`    card: ${text.replace(/\s+/g, " ").slice(0, 160)}`);
        assert.match(text, /e2e-agent/);
        assert.match(text, /\$0\.025/);
        assert.match(text, /price card e2e/);
        await app.click("spend-decline");
        const d = await declined;
        assert.equal(d.structuredContent?.error?.code, "confirm.declined", JSON.stringify(d));
        assert.equal(fal.posts(), postsBefore, "nothing submitted after a decline");
        assert.equal((await app.project()).rev, revBefore, "no placeholder after a decline");

        // Approved: the placeholder appears at once and the worker fills it.
        const approved = mcp.call("generate_image", { ...args, confirm: await quote() });
        await app.find("spend-card", 30000);
        const t0 = Date.now();
        await app.click("spend-approve");
        const r = await approved;
        const tApproved = Date.now() - t0;
        assert.equal(r.isError, false, JSON.stringify(r));
        const { jobId, itemId, line } = r.structuredContent;
        assert.ok(line.includes(itemId) && /pending/.test(line), line);
        const placed = await app.waitFor(async () => {
          const p = await app.project();
          return p.items.find((i) => i.id === itemId) ? p : null;
        }, "the placeholder on the timeline");
        const filled = await app.waitFor(async () => {
          const it = await detail(app, itemId).catch(() => null);
          return it && !it.pending && it.mediaItemId ? it : null;
        }, "the placeholder to be filled", 90000);
        const tFilled = Date.now() - t0;
        ctx.log(`    approve → tool result ${tApproved} ms; → filled ${tFilled} ms (job ${jobId}, media ${filled.mediaItemId}, rev ${placed.rev})`);
        assert.equal(fal.posts(), postsBefore + 1, "one submission");

        // The agent's undo removes placeholder and fill together.
        const u = await mcp.call("undo_my_changes", {});
        assert.equal(u.isError, false, JSON.stringify(u));
        await app.waitFor(async () => !(await app.project()).items.some((i) => i.id === itemId), "the clip to be undone");
      } finally {
        mcp.close();
      }
    },
  },

  {
    // extend-ai-generation-actions task 5.2a (Windows, stand-in provider): an MCP agent upscales a clip within the
    // session's budget (price card, then a take above the clip); a second action over the budget waits, with nothing
    // placed or sent, until the person confirms it in the Generate panel.
    name: "ai actions: an agent's upscale within budget lands as a take; one over budget waits for the person in the app",
    timeoutMs: 6 * 60 * 1000,
    async run(ctx) {
      const { app, fal } = ctx;
      fal.finish();
      const project = "AI Actions E2E";
      await newProject(app, project);
      const mcp = startMcp(ctx, ["--project", project]);
      try {
        await mcp.request("initialize", {
          protocolVersion: "2025-06-18",
          capabilities: {},
          clientInfo: { name: "e2e-agent", version: "1.0" },
        });
        const added = await mcp.call("add_media", { paths: [ctx.media.video] });
        assert.equal(added.isError, false, JSON.stringify(added));
        const clip = await app.waitFor(async () => (await app.project()).items.find((i) => i.kind === "video"), "the clip on the timeline");
        const args = { action: "upscale", item: clip.id };
        const q1 = await mcp.call("ai_clip_action", args);
        assert.equal(q1.isError, false, JSON.stringify(q1));
        const estimate = q1.structuredContent.estimateUsd;
        // The session's budget fits one upscale of the clip, not two.
        await app.invoke("set_spend_cap", { usd: Math.ceil(estimate * 150) / 100 });
        const postsBefore = fal.posts();

        // 1. Within budget: the person approves the price card; the take fills on the lane above.
        const approved = mcp.call("ai_clip_action", { ...args, confirm: q1.structuredContent.quoteId });
        await app.find("spend-card", 30000);
        await app.click("spend-approve");
        const r1 = await approved;
        assert.equal(r1.isError, false, JSON.stringify(r1));
        const take = await app.waitFor(async () => {
          const it = await detail(app, r1.structuredContent.itemId).catch(() => null);
          return it && !it.pending && it.mediaItemId ? it : null;
        }, "the take to be filled", 120000);
        assert.notEqual(take.trackId, clip.trackId, "the take is on its own lane");
        assert.equal(fal.posts(), postsBefore + 1, "one submission");
        ctx.log(`    within budget: take ${take.id} on ${take.trackId}, $${estimate}`);

        // 2. Over budget: no price card, nothing placed or sent; the agent is told it waits.
        const q2 = await mcp.call("ai_clip_action", args);
        assert.equal(q2.structuredContent.needsConfirmation, true, JSON.stringify(q2));
        const rev = (await app.project()).rev;
        const r2 = await mcp.call("ai_clip_action", { ...args, confirm: q2.structuredContent.quoteId });
        assert.equal(r2.structuredContent.status, "needsConfirmation", JSON.stringify(r2));
        assert.equal(await app.exists("spend-card"), false, "no price card for an over-budget request");
        assert.equal(fal.posts(), postsBefore + 1, "nothing sent while it waits");
        assert.equal((await app.project()).rev, rev, "nothing placed while it waits");

        // The person confirms it in the Generate panel; it runs and fills a take.
        await app.click("rail-generate");
        await app.find("gen-job-waiting", 30000);
        await app.click("gen-approve");
        const jobId = r2.structuredContent.jobId;
        await app.waitFor(async () => {
          const st = await mcp.call("generation_status", { id: jobId });
          return st.structuredContent.status === "succeeded" ? st : null;
        }, "the confirmed job to finish", 120000);
        assert.equal(fal.posts(), postsBefore + 2, "sent once the person confirmed");
        ctx.log(`    over budget: ${r2.structuredContent.overBudget.join("; ")}; confirmed in the app`);
      } finally {
        mcp.close();
      }
    },
  },

  {
    // unify-agent-tool-layer task 7.1.
    name: "feedback: an agent's send_feedback appears in Help > Feedback to edit, copy and delete; no network request",
    timeoutMs: 3 * 60 * 1000,
    async run(ctx) {
      const { app, fal } = ctx;
      // Every way out the command line knows (proxies, provider and update addresses) leads to this trap.
      let connections = 0;
      const trap = net.createServer((s) => {
        connections += 1;
        s.destroy();
      });
      await new Promise((r) => trap.listen(0, "127.0.0.1", r));
      const trapUrl = `http://127.0.0.1:${trap.address().port}`;
      const blocked = Object.fromEntries(
        ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "OVE_FAL_QUEUE_URL", "OVE_OPENAI_URL", "OVE_ELEVENLABS_URL", "OVE_ANTHROPIC_BASE_URL", "OVE_UPDATE_URL"].map((k) => [k, trapUrl]),
      );
      const falBefore = fal.posts() + fal.statusPolls();
      const summary = "The apply_timeline receipt does not say which track a moved item ended on (feedback e2e).";
      const mcp = startMcp(ctx, [], blocked);
      try {
        await mcp.request("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "e2e-agent", version: "1.0" } });
        const r = await mcp.call("send_feedback", { category: "confusing", severity: "low", summary });
        assert.equal(r.isError, false, JSON.stringify(r));
        assert.equal(r.structuredContent.stored, true);
        assert.equal(r.structuredContent.sent, false);
        const again = await mcp.call("send_feedback", { category: "confusing", severity: "low", summary });
        assert.equal(again.structuredContent.duplicate, true, "an exact duplicate is not stored again");
      } finally {
        mcp.close();
        trap.close();
      }
      assert.equal(connections, 0, "the MCP session made no network connection");

      await goHome(app);
      await app.click("help");
      await app.click("help-feedback");
      await app.find("feedback-queue");
      const rows = await app.waitFor(async () => {
        const list = (await app.invoke("feedback_drafts"));
        return list.length ? list : null;
      }, "the report in the queue");
      const mine = rows.find((d) => d.summary === summary);
      assert.ok(mine, JSON.stringify(rows));
      assert.equal(mine.from, "e2e-agent");
      const row = await app.find("feedback-draft");
      assert.match(await app.textOf(row), /e2e-agent/);
      // Edit and save it, then delete it.
      await app.type("feedback-draft-text", `${summary} Seen twice.`);
      await app.click("feedback-draft-save");
      await app.waitFor(async () => {
        const d = (await app.invoke("feedback_drafts")).find((x) => x.id === mine.id);
        return d && d.edited && /Seen twice\.$/.test(d.summary);
      }, "the edit to be saved");
      await app.click("feedback-draft-delete");
      await app.waitFor(async () => !(await app.invoke("feedback_drafts")).some((x) => x.id === mine.id), "the report to be deleted");
      await app.clickText("Close", "feedback-queue");
      await app.waitFor(async () => !(await app.exists("feedback-queue")), "the Feedback window to close");
      assert.equal(fal.posts() + fal.statusPolls(), falBefore, "nothing reached a provider");
      ctx.log(`    report ${mine.id} queued, edited and deleted; 0 network connections`);
    },
  },

  {
    name: "settings: every section opens; a rebound shortcut persists; the assistant key test (mock)",
    async run(ctx) {
      const { app } = ctx;
      await goHome(app);
      await app.click("nav-settings");
      await app.find("settings");
      for (const s of ["library", "keys", "generation", "assistant", "agents", "integrations", "shortcuts", "privacy", "about"]) {
        await app.click(`set-${s}`);
        const label = await app.text(`set-${s}`);
        await app.waitFor(async () => {
          const heads = await app.all('[data-testid="settings"] section h3');
          const texts = await Promise.all(heads.map((h) => app.textOf(h)));
          return texts.some((t) => label.startsWith(t) || t.startsWith(label.split(" ")[0]));
        }, `the ${label} section`);
      }
      await app.click("set-shortcuts");
      await app.click("bind-split");
      await app.waitFor(async () => (await app.text("bind-split")) === "Press a shortcut…", "key capture");
      await app.keys("g");
      await app.waitFor(async () => (await app.text("bind-split")).toLowerCase() === "g", "split bound to G");
      // A chord another action uses asks first: X marks the clip.
      await app.click("bind-split");
      await app.keys("x");
      await app.find("keymap-conflict");
      await app.click("keymap-cancel");
      assert.equal((await app.text("bind-split")).toLowerCase(), "g", "Cancel changes nothing");
      // Away and back: still G (kept in preferences.json; the restart flow checks it after a relaunch).
      await app.click("nav-home");
      await app.click("nav-settings");
      await app.click("set-shortcuts");
      assert.equal((await app.text("bind-split")).toLowerCase(), "g");

      // Every service's key is on the API keys page; the assistant's key test runs there.
      await app.click("set-keys");
      for (const id of ["anthropic", "fal", "openai", "elevenlabs", "pexels"]) await app.find(`key-${id}`);
      await app.click("agent-key-test");
      await app.waitFor(async () => !/Checking/.test(await app.text("agent-key-check")), "the key check", 30000);
      const check = await app.find("agent-key-check");
      ctx.log(`    key test: ${await app.textOf(check)}`);
      assert.match(await check.getAttribute("class"), /key-ok/, await app.textOf(check));
      ctx.rebound = true;
    },
  },

  {
    name: "appearance: clip colours per kind in each palette pass the axe contrast check; only reviewed languages listed",
    async run(ctx) {
      const { app } = ctx;
      await goHome(app);
      // The sample project has video clips, a title and captions.
      await app.click("help");
      await app.click("help-sample");
      await app.find("editor");
      await app.waitFor(async () => (await app.count("clip")) > 3, "the sample's clips");
      const kinds = await app.driver.executeScript(
        `return [...document.querySelectorAll('[data-testid="clip"]')].map((c) => c.dataset.clipKind ?? "");`,
      );
      ctx.log(`    clip kinds: ${[...new Set(kinds)].join(", ")}`);
      assert.ok(kinds.includes("video") && kinds.includes("text") && kinds.includes("caption"), kinds.join(","));
      // axe-core (MPL-2.0, a test-only dependency) runs in the app's own web view.
      const axeSource = fs.readFileSync(AXE, "utf8");
      await app.driver.executeScript(axeSource);
      const contrast = async (selector) =>
        app.driver.executeAsyncScript(
          `const cb = arguments[arguments.length - 1];
           window.axe.run(document.querySelectorAll(arguments[0]), { runOnly: { type: "rule", values: ["color-contrast"] } })
             .then((r) => cb({ violations: r.violations.flatMap((v) => v.nodes.map((n) => n.target.join(" ") + ": " + n.failureSummary)),
                               passes: r.passes.reduce((s, v) => s + v.nodes.length, 0),
                               incomplete: r.incomplete.reduce((s, v) => s + v.nodes.length, 0) }))
             .catch((e) => cb({ error: String(e) }));`,
          selector,
        );
      const palettes = [
        ["default", {}],
        ["colorblind", {}],
        // A very light colour: labels switch to dark text.
        ["default", { video: "#f4f1c8", audio: "#e6f7ff" }],
      ];
      for (const [clipPalette, clipColors] of palettes) {
        await app.invoke("preferences_update", { patch: { clipPalette, clipColors } });
        await sleep(300);
        // The timeline's labels (clips with a picture behind them are reported as incomplete: axe cannot read an
        // image's colours), then the Appearance swatches, which show each kind's label on its plain colour.
        const timeline = await contrast('[data-testid="clip"] .clip-label');
        assert.ok(!timeline.error, timeline.error);
        assert.deepEqual(timeline.violations, [], `timeline, ${clipPalette} ${JSON.stringify(clipColors)}`);
        ctx.log(`    ${clipPalette} ${JSON.stringify(clipColors)}: timeline labels ${timeline.passes} pass, ${timeline.incomplete} not decidable`);
      }
      await goHome(app);
      await app.click("nav-settings");
      await app.click("set-appearance");
      await app.find("appearance-settings");
      await app.driver.executeScript(axeSource);
      for (const [clipPalette, clipColors] of palettes) {
        await app.invoke("preferences_update", { patch: { clipPalette, clipColors } });
        await sleep(300);
        const swatches = await contrast(".clip-swatch");
        assert.ok(!swatches.error, swatches.error);
        assert.deepEqual(swatches.violations, [], `swatches, ${clipPalette} ${JSON.stringify(clipColors)}`);
        assert.equal(swatches.passes, 7, "all seven kinds decided");
        ctx.log(`    ${clipPalette} ${JSON.stringify(clipColors)}: 7 swatches pass`);
      }
      await app.invoke("preferences_update", { patch: { clipPalette: "default", clipColors: {} } });
      // Settings → General lists Same as system and English only (no unreviewed language).
      await app.click("set-general");
      const langs = await app.driver.executeScript(
        `return [...document.querySelector('[data-testid="language-select"]').options].map((o) => o.value);`,
      );
      assert.deepEqual(langs, ["system", "en"]);
    },
  },

  {
    name: "shortcuts: in each preset, split, export and fullscreen fire from their chords and no OS shortcut takes them",
    async run(ctx) {
      const { app, media } = ctx;
      await newProject(app, "Presets E2E");
      const view = await importWithButton(ctx, [media.video]);
      const [clip] = mainClips(view);
      // A chord: modifiers held down while the key is pressed.
      const ctrl = (k) => [[Key.CONTROL], k];
      const plain = (k) => [[], k];
      const chord = async ([mods, k]) => {
        let a = app.driver.actions({ async: true });
        for (const m of mods) a = a.keyDown(m);
        a = a.sendKeys(k);
        for (const m of [...mods].reverse()) a = a.keyUp(m);
        await a.perform();
      };
      // Windows chords per preset (docs/keymaps.md); macOS uses Command in their place.
      const PRESETS = {
        default: { split: plain("b"), export: ctrl("e"), fullscreen: plain("f") },
        premiere: { split: ctrl("k"), export: ctrl("m"), fullscreen: plain("`") },
        resolve: { split: ctrl("\\"), export: ctrl("e"), fullscreen: plain("p") },
        finalcut: { split: ctrl("b"), export: ctrl("e"), fullscreen: [[Key.CONTROL, Key.SHIFT], "f"] },
        capcut: { split: ctrl("b"), export: ctrl("e"), fullscreen: plain("f") },
      };
      const stillOurs = async (what) => {
        // No OS shortcut took the chord: the window is still shown and has the keyboard.
        const state = await app.driver.executeScript("return [document.visibilityState, document.hasFocus()];");
        assert.deepEqual(state, ["visible", true], `${what}: the window lost the keyboard or was hidden`);
      };
      // The person's keymap (the settings flow rebinds split) comes back at the end, for the restart flow.
      const saved = (await app.invoke("preferences_get")).preferences.keymap;
      try {
        for (const [preset, keys] of Object.entries(PRESETS)) {
          await app.invoke("preferences_update", { patch: { keymap: { preset, overrides: {} } } });
          await sleep(200);
          // Split: the playhead inside the clip, then the preset's chord.
          await clickClip(app, clip.id, 0.5);
          // The click seeks; split works once the playhead is inside the clip (the Split button says so).
          await app.waitFor(async () => (await app.find("split")).isEnabled(), `${preset}: playhead inside the clip`);
          const before = mainClips(await app.project()).length;
          await chord(keys.split);
          await app.waitFor(async () => mainClips(await app.project()).length === before + 1, `${preset}: split`);
          await stillOurs(`${preset} split`);
          await chord(ctrl("z"));
          await app.waitFor(async () => mainClips(await app.project()).length === before, `${preset}: undo the split`);
          // Export: the dialog opens; its Close button closes it.
          await chord(keys.export);
          await app.find("export-dialog");
          await stillOurs(`${preset} export`);
          await app.click('[data-testid="export-dialog"] button[aria-label="Close"]');
          await app.waitGone("export-dialog");
          // Fullscreen: the viewer fills the window; Esc leaves.
          await chord(keys.fullscreen);
          await app.waitFor(
            async () => (await (await app.find("viewer-area")).getAttribute("data-full")) === "true",
            `${preset}: fullscreen`,
          );
          await stillOurs(`${preset} fullscreen`);
          await app.keys(Key.ESCAPE);
          await app.waitFor(
            async () => (await (await app.find("viewer-area")).getAttribute("data-full")) === "false",
            `${preset}: leave fullscreen`,
          );
          ctx.log(`    ${preset}: split, export and fullscreen fired`);
        }
      } finally {
        await app.invoke("preferences_update", { patch: { keymap: saved } });
      }
    },
  },

  {
    name: "resilience: a forced panic in a worker and in the viewer shows an error; the app stays usable; the log has the backtrace",
    async run(ctx) {
      const { app } = ctx;
      await goHome(app);
      await app.takePageEvents();
      // A background worker panics: the command answers with the contained error instead of hanging.
      await assert.rejects(app.invoke("debug_panic_worker"), /worker_panic/, "the worker's panic comes back as worker_panic");
      // The viewer thread panics: the error reaches the window as a toast and the thread keeps serving.
      await app.invoke("debug_panic_viewer");
      // Exactly the viewer's error, as a worker_panic toast; anything else on the page is a problem of this flow.
      const seen = { regionErrors: [], toasts: [], console: [] };
      await app.waitFor(async () => {
        const e = await app.takePageEvents();
        for (const k of Object.keys(seen)) seen[k].push(...e[k]);
        return seen.toasts.length > 0;
      }, "an error toast for the viewer's panic");
      assert.deepEqual(seen.toasts.map((t) => t.code), ["worker_panic"], "one toast, the viewer's worker_panic");
      assert.deepEqual([...seen.regionErrors, ...seen.console], [], "no error cards or console errors from the panics");
      // The window still works: a dialog opens and closes, and a project opens and imports a clip.
      await app.click("nav-changelog");
      await app.find("whats-new");
      await app.keys(Key.ESCAPE);
      await app.waitGone("whats-new");
      await newProject(app, "After Panics");
      await importWithButton(ctx, [ctx.media.video]);
      // Both panics are in the log with a backtrace (the run's log check allows exactly these two messages).
      const records = logRecords(app.info.logDir);
      for (const what of ["forced worker panic (diagnostics)", "forced viewer panic (diagnostics)"]) {
        const r = records.find((x) => x.includes(`panic: ${what}`));
        assert.ok(r, `"${what}" is in the log`);
        assert.match(r, /backtrace:\n\s*\S/, `"${what}" has a backtrace`);
      }
    },
  },

  {
    name: "resilience: close and reopen the app; the project, its edits and settings are intact",
    async run(ctx) {
      let { app } = ctx;
      const { media } = ctx;
      await newProject(app, "Reopen E2E");
      let view = await importWithButton(ctx, [media.video]);
      const [clip] = mainClips(view);
      await clickClip(app, clip.id, 0.5);
      await app.click("split");
      await app.waitFor(async () => mainClips(await app.project()).length === 2, "the split");
      await app.find("inspector");
      await app.setRange("insp-opacity", 0.25);
      await app.waitFor(async () => (await detail(app, clip.id)).opacity === 0.25, "opacity 0.25");
      view = await app.project();
      const before = shape(view);

      await ctx.restart(); // closes the window like the person would, then launches the app again
      app = ctx.app;
      assert.ok(!fs.existsSync(path.join(view.bundle, ".lock.holder")), "the project lock was released on close");
      const after = shape(await openFromHome(app, "Reopen E2E"));
      assert.deepEqual(after.items, before.items, "items survive a restart");
      assert.equal((await detail(app, clip.id)).opacity, 0.25);
      if (ctx.rebound) {
        // Shortcuts are kept in preferences.json, not in the web profile (msedgedriver gives every launch a new one).
        await goHome(app);
        await app.click("nav-settings");
        await app.click("set-shortcuts");
        assert.equal((await app.text("bind-split")).toLowerCase(), "g", "the rebound shortcut survives a restart");
        await app.click("bind-reset-all");
        await app.waitFor(async () => (await app.text("bind-split")).toLowerCase() === "b", "defaults restored");
      }
    },
  },

  {
    name: "transport: frame step, Home/End, J/K/L shuttle, play/pause, timecode entry, loop and scrub on a source file",
    async run(ctx) {
      const { app, media } = ctx;
      await newProject(app, "Transport E2E");
      const view = await importWithButton(ctx, [media.video]);
      const [clip] = mainClips(view);
      await clickClip(app, clip.id, 0.2);
      if ((await (await app.find("preview-source")).getAttribute("aria-checked")) !== "true") await app.click("preview-source");
      const state = () => app.invoke("playback_state");
      let last = null;
      const until = (what, test) =>
        app.waitFor(async () => ((s) => ((last = s), test(s) ? s : null))(await state()), what, 10000, 50).catch((e) => {
          throw new Error(`${e.message}; last state ${JSON.stringify(last)}`);
        });
      await until("the source in the viewer", (s) => s.hasMedia && s.totalFrames > 0);
      // Opening the source ends with a seek to the clicked point; let it land before the keys.
      await sleep(1500);
      const blur = () => app.driver.executeScript("document.activeElement && document.activeElement.blur()");
      await blur();
      // Home, then the step key ten times: exactly ten frames on.
      await app.keys(Key.HOME);
      await until("Home goes to the first frame", (s) => s.frame === 0 && !s.playing);
      for (let i = 0; i < 10; i++) await app.keys(Key.ARROW_RIGHT);
      await until("ten frame steps", (s) => s.frame === 10);
      await app.keys(Key.ARROW_LEFT);
      await until("one step back", (s) => s.frame === 9);
      // End: the last frame.
      await app.keys(Key.END);
      const end = await until("End goes to the last frame", (s) => s.frame === s.totalFrames - 1);
      ctx.log(`    frames 0..${end.totalFrames - 1} at ${end.frameRate} fps; 10 steps from Home gave frame 10`);
      await app.keys(Key.HOME);
      await until("back to the start", (s) => s.frame === 0);
      // J/K/L: L plays 1× then 2×; K pauses; J plays −1× then −2×.
      await app.keys("l");
      await until("L plays forward at 1×", (s) => s.playing && s.speed === 1);
      await app.keys("l");
      await until("L again plays at 2×", (s) => s.playing && s.speed === 2);
      await until("the playhead moves forward", (s) => s.frame > 10);
      await app.keys("k");
      const paused = await until("K pauses", (s) => !s.playing);
      assert.ok(paused.frame > 0, "playback moved the playhead");
      await app.keys("j");
      await until("J plays in reverse at −1×", (s) => s.playing && s.speed === -1);
      await app.keys("j");
      await until("J again plays in reverse at −2×", (s) => s.playing && s.speed === -2);
      await app.keys("k");
      await until("K pauses again", (s) => !s.playing);
      // The play button and Space toggle playback.
      await app.click("play");
      await until("the play button plays", (s) => s.playing);
      await app.click("play");
      await until("the play button pauses", (s) => !s.playing);
      await blur();
      await app.keys(Key.SPACE);
      await until("Space plays", (s) => s.playing);
      await app.keys(Key.SPACE);
      await until("Space pauses", (s) => !s.playing);
      // A typed timecode seeks to that frame.
      const fps = Math.round(end.frameRate ?? 30);
      await app.click("timecode");
      const input = await app.find("timecode-input");
      await app.replaceText(input, "00:00:01:05");
      await input.sendKeys(Key.ENTER);
      await until("the timecode seek", (s) => s.frame === fps + 5);
      // Loop: on, and playback from near the end wraps to the start.
      await app.click("loop");
      await until("loop on", (s) => s.looping);
      await app.invoke("transport", { command: { kind: "seekFrame", frame: end.totalFrames - 5 } });
      await app.invoke("transport", { command: { kind: "play" } });
      await until("looped playback wraps to the start", (s) => s.playing && s.frame < end.totalFrames / 2);
      await app.invoke("transport", { command: { kind: "pause" } });
      await app.click("loop");
      await until("loop off", (s) => !s.looping);
      // Scrub: a drag along the ruler moves the playhead with the pointer.
      const before = (await state()).frame;
      await app.drag(await app.find('[data-testid="timeline"] .ruler'), 120, 0, { x: -200, y: 0 });
      await until("the scrub moved the playhead", (s) => s.frame !== before);
      ctx.log("    step, Home/End, J/K/L at ±1× and ±2×, play button, Space, timecode 00:00:01:05, loop and scrub all checked");
      await app.click("preview-timeline");
    },
  },

  {
    name: "matrix playback: every matrix file plays 3 s in the viewer with the UI idle and with an animating panel",
    timeoutMs: 20 * 60 * 1000,
    async run(ctx) {
      const { app, media } = ctx;
      const dir = path.dirname(media.video);
      const files = fs
        .readdirSync(dir)
        .filter((n) => !n.startsWith("audio_") && /\.(mp4|mov|mkv|mxf|webm)$/i.test(n))
        .sort();
      await newProject(app, "Matrix E2E");
      const rows = [];
      for (const ui of ["idle", "animating panel"]) {
        if (ui !== "idle") {
          // A panel-sized element animated every display frame (transform, shadow and text), standing in for a panel
          // that animates while the viewer plays.
          await app.driver.executeScript(`
            const el = document.createElement("div");
            el.id = "e2e-anim";
            el.style.cssText = "position:fixed;right:24px;bottom:24px;width:320px;height:240px;z-index:9999;background:#334;color:#fff;font:14px sans-serif;";
            document.body.appendChild(el);
            let n = 0;
            const step = () => {
              n++;
              el.style.transform = "rotate(" + (n % 360) + "deg) scale(" + (0.8 + 0.2 * Math.sin(n / 10)) + ")";
              el.style.boxShadow = "0 0 " + (n % 40) + "px #8af";
              el.textContent = "frame " + n;
              window.__e2eAnim = requestAnimationFrame(step);
            };
            step();`);
        }
        for (const f of files) {
          const file = path.join(dir, f);
          const info = await app.invoke("open_media", { path: file }).catch((e) => ({ refused: String(e.message ?? e) }));
          if (info.refused) {
            rows.push({ file: f, ui, refused: info.refused.slice(0, 80) });
            continue;
          }
          await app.invoke("transport", { command: { kind: "goToStart" } });
          const d0 = await app.invoke("diagnostics");
          await app.invoke("transport", { command: { kind: "play" } });
          const t0 = Date.now();
          await sleep(3000);
          const s = await app.invoke("playback_state");
          const secs = (Date.now() - t0) / 1000;
          await app.invoke("transport", { command: { kind: "pause" } });
          const d1 = await app.invoke("diagnostics");
          const fps = s.frameRate ?? 30;
          const due = Math.min(s.totalFrames, Math.round(secs * fps));
          rows.push({
            file: f,
            ui,
            size: `${info.width}×${info.height}`,
            fps: Math.round(fps * 100) / 100,
            decode: d1.decodePath,
            due,
            reached: s.frame,
            presented: d1.viewer.presentedFrames - d0.viewer.presentedFrames,
            dropped: d1.droppedFrames,
            avOffsetMs: d1.avOffsetMs,
          });
          const r = rows[rows.length - 1];
          ctx.log(`    ${ui}: ${f} ${r.size} ${r.fps} fps ${r.decode}: frame ${r.reached}/${r.due} due, presented ${r.presented}, dropped ${r.dropped}`);
        }
        if (ui !== "idle") await app.driver.executeScript("cancelAnimationFrame(window.__e2eAnim); document.getElementById('e2e-anim')?.remove();");
      }
      fs.writeFileSync(path.join(ctx.out, "matrix-playback.json"), JSON.stringify(rows, null, 2));
      ctx.log(`    ${rows.length} rows written to matrix-playback.json`);
      assert.ok(rows.some((r) => !r.refused), "files played");
    },
  },

  {
    name: "activity flood: 1,000 agent applies in 10 s over the control link keep the page's frames under 16 ms",
    timeoutMs: 5 * 60 * 1000,
    async run(ctx) {
      const { app } = ctx;
      await newProject(app, "Flood E2E");
      const ep = JSON.parse(fs.readFileSync(path.join(ctx.library, ".ove-control.json"), "utf8"));
      // One request per connection, as `ove` sends them.
      const call = (method, params) =>
        new Promise((resolve, reject) => {
          const s = net.connect(ep.port, "127.0.0.1", () => s.write(`${JSON.stringify({ token: ep.token, method, params })}\n`));
          let buf = "";
          s.on("data", (d) => {
            buf += d;
            if (buf.includes("\n")) {
              s.end();
              const r = JSON.parse(buf);
              if (r.ok) resolve(r.result);
              else reject(new Error(JSON.stringify(r.error)));
            }
          });
          s.on("error", reject);
        });
      const bundle = (await call("context", {})).project.bundle;
      const actor = { kind: "mcp", session: "flood", client: "e2e-flood" };
      // 400 text items to outline.
      const items = Array.from({ length: 400 }, (_, i) => ({
        op: "addItem",
        item: { id: `f${i}`, trackId: "t_text", type: "text", startTime: i * 0.25, endTime: i * 0.25 + 0.25, textContent: `T${i}` },
      }));
      await call("apply", { bundle, ops: items, source: "mcp", actor, summary: "add 400 titles" });
      await app.waitFor(async () => (await app.count('[data-testid="clip"]')) >= 400, "400 items drawn");
      // Frame times in the page while the flood runs: requestAnimationFrame intervals and long tasks.
      await app.driver.executeScript(`
        window.__flood = { frames: [], long: [] };
        let last = performance.now();
        const tick = (t) => { window.__flood.frames.push(t - last); last = t; window.__floodRaf = requestAnimationFrame(tick); };
        window.__floodRaf = requestAnimationFrame(tick);
        try {
          window.__floodObs = new PerformanceObserver((l) => l.getEntries().forEach((e) => window.__flood.long.push(e.duration)));
          window.__floodObs.observe({ entryTypes: ["longtask"] });
        } catch {}`);
      // OVE_E2E_PROFILE=1 (Windows): a CPU profile of the page during the flood, saved as flood.cpuprofile with the
      // functions that took the most time.
      const profile = process.env.OVE_E2E_PROFILE === "1";
      const metrics = async () => Object.fromEntries((await app.cdp("Performance.getMetrics")).metrics.map((m) => [m.name, m.value]));
      let m0 = null;
      if (profile) {
        await app.cdp("Performance.enable");
        m0 = await metrics();
        m0.presented = (await app.invoke("diagnostics")).viewer.presentedFrames;
        await app.cdp("Profiler.enable");
        await app.cdp("Profiler.setSamplingInterval", { interval: 200 });
        await app.cdp("Profiler.start");
      }
      const t0 = Date.now();
      let applied = 0;
      // At most 16 requests in flight (the link answers server.busy above 32); a refusal is retried once.
      const pending = new Set();
      const refusals = {};
      const send = (i) =>
        call("apply", { bundle, ops: [{ op: "updateItem", id: `f${(i * 37) % 400}`, set: { textContent: `T${i}` } }], source: "mcp", actor, summary: `flood ${i}` });
      const flood = async () => {
      for (let i = 0; i < 1000; i++) {
        const wait = t0 + i * 10 - Date.now();
        if (wait > 0) await sleep(wait);
        while (pending.size >= 16) await Promise.race(pending);
        const job = send(i)
          .catch(() => send(i))
          .then(
            () => applied++,
            (e) => {
              const code = /"code":"([^"]+)"/.exec(String(e.message))?.[1] ?? "error";
              refusals[code] = (refusals[code] ?? 0) + 1;
            },
          )
          .finally(() => pending.delete(job));
        pending.add(job);
      }
      await Promise.all(pending);
      };
      // OVE_E2E_TRACE=1 (Windows): a DevTools trace of the flood, saved as flood-trace.json, with the busiest kinds of
      // work per thread.
      if (process.env.OVE_E2E_TRACE === "1") {
        const { events } = await app.trace(flood);
        fs.writeFileSync(path.join(ctx.out, "flood-trace.json"), JSON.stringify({ traceEvents: events }));
        ctx.log(`    trace: flood-trace.json (${events.length} events); busiest work per thread:\n${traceSummary(events)}`);
      } else await flood();
      const seconds = (Date.now() - t0) / 1000;
      if (profile) {
        const { profile: p } = await app.cdp("Profiler.stop");
        fs.writeFileSync(path.join(ctx.out, "flood.cpuprofile"), JSON.stringify(p));
        ctx.log(`    profile: flood.cpuprofile; most self time:\n${topFunctions(p, 25)}`);
        const m1 = await metrics();
        m1.presented = (await app.invoke("diagnostics")).viewer.presentedFrames;
        const keys = ["TaskDuration", "ScriptDuration", "LayoutDuration", "RecalcStyleDuration", "LayoutCount", "RecalcStyleCount", "Nodes", "JSEventListeners", "presented"];
        ctx.log(`    page metrics during the flood: ${keys.map((k) => `${k} ${(k.endsWith("Duration") ? (m1[k] - m0[k]) * 1000 : m1[k] - m0[k]).toFixed(0)}${k.endsWith("Duration") ? " ms" : ""}`).join(", ")}`);
      }
      await sleep(500);
      const r = await app.driver.executeScript(`
        cancelAnimationFrame(window.__floodRaf); window.__floodObs?.disconnect();
        return window.__flood;`);
      const f = r.frames.slice(1).sort((a, b) => a - b);
      const q = (p) => f[Math.min(f.length - 1, Math.floor(p * f.length))];
      const over = f.filter((x) => x > 16.7).length;
      const outlined = await app.count('[data-testid="activity-outline"]').catch(() => -1);
      ctx.log(
        `    ${applied} applies in ${seconds.toFixed(1)} s; ${f.length} frames: interval p50 ${q(0.5).toFixed(1)} ms, p95 ${q(0.95).toFixed(1)} ms, p99 ${q(0.99).toFixed(1)} ms, max ${f[f.length - 1].toFixed(1)} ms; ${over} over 16.7 ms; long tasks ${r.long.length} (max ${Math.max(0, ...r.long).toFixed(0)} ms); outlines ${outlined}`,
      );
      if (Object.keys(refusals).length) ctx.log(`    refused: ${JSON.stringify(refusals)}`);
      ctx.flood = { applied, seconds, p50: q(0.5), p95: q(0.95), p99: q(0.99), max: f[f.length - 1], over, frames: f.length, long: r.long };
      assert.equal(applied, 1000, "every apply landed");
      assert.ok(q(0.95) <= 16.7, `95% of frames within 16.7 ms (p95 ${q(0.95).toFixed(1)} ms)`);
    },
  },

  {
    name: "control link: the endpoint file is readable only by this user and the system; ove reaches the app with it",
    async run(ctx) {
      const { app } = ctx;
      await newProject(app, "Link E2E");
      const file = path.join(ctx.library, ".ove-control.json");
      assert.ok(fs.existsSync(file), `${file} exists while the app runs`);
      const ep = JSON.parse(fs.readFileSync(file, "utf8"));
      assert.ok(ep.port > 0 && ep.token.length >= 32, "port and token");
      if (WINDOWS) {
        // Who may read it: the file inherits the library folder's ACL.
        const acl = execFileSync("icacls", [file], { encoding: "utf8" });
        const who = acl
          .split(/\r?\n/)
          .map((l) => l.replace(file, "").trim())
          .filter((l) => l.includes(":("))
          .map((l) => l.split(":(")[0]);
        ctx.log(`    ${file} ACL: ${who.join(", ")}`);
        const me = `${process.env.USERDOMAIN}\\${process.env.USERNAME}`.toLowerCase();
        const allowed = (w) => {
          const x = w.toLowerCase();
          return x === me || x === "nt authority\\system" || x === "builtin\\administrators";
        };
        assert.ok(who.length > 0 && who.every(allowed), `only this user, SYSTEM and Administrators: ${who.join(", ")}`);
      }
      // The command line reaches the running app through the link.
      const out = execFileSync(ctx.ove, ["--library", ctx.library, "app", "context", "--json"], { env: ctx.env, encoding: "utf8" });
      const c = JSON.parse(out);
      assert.equal(c.project?.name, "Link E2E", out);
      ctx.log(`    ove app context: project "${c.project.name}" through port ${ep.port}`);
    },
  },

  {
    name: "audio device: playback follows a change of the system's default output device within 1 s",
    async run(ctx) {
      const { app, media } = ctx;
      if (!WINDOWS) {
        ctx.log("    skipped: switching the default output device is scripted on Windows only");
        return;
      }
      const script = path.join(path.dirname(fileURLToPath(import.meta.url)), "lib", "default-audio.ps1");
      const ps = (...args) =>
        execFileSync("powershell", ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", script, ...args], { encoding: "utf8" });
      const devices = ps("list")
        .split(/\r?\n/)
        .filter(Boolean)
        .map((l) => {
          const [id, name, def] = l.split("|");
          return { id, name, isDefault: def === "default" };
        });
      const original = devices.find((d) => d.isDefault);
      const other = devices.find((d) => !d.isDefault);
      if (!original || !other) {
        ctx.log(`    skipped: ${devices.length} output device(s); a change needs two`);
        return;
      }
      await newProject(app, "Audio Device E2E");
      await importWithButton(ctx, [media.video]);
      await app.invoke("set_volume", { volume: 0.05, muted: false });
      const diag = () => app.invoke("diagnostics");
      await app.invoke("transport", { command: { kind: "play" } });
      try {
        const start = await app.waitFor(async () => {
          const d = await diag();
          return d.audioAvailable && d.audioDevice ? d : null;
        }, "audio playing on a device");
        ctx.log(`    playing on "${start.audioDevice}" (default "${original.name}"); switching to "${other.name}"`);
        const frame0 = (await app.invoke("playback_state")).frame;
        const t0 = Date.now();
        ps("set", other.id);
        const moved = await app.waitFor(async () => {
          const d = await diag();
          return d.audioDeviceChanges > start.audioDeviceChanges && d.audioDevice === other.name ? d : null;
        }, "playback on the new device", 5000, 50);
        const took = Date.now() - t0;
        const s = await app.invoke("playback_state");
        ctx.log(`    on "${moved.audioDevice}" after ${took} ms (device changes ${moved.audioDeviceChanges}); still playing: ${s.playing}, frame ${frame0} -> ${s.frame}`);
        assert.ok(took <= 1000 + 400, `the output moved within 1 s (${took} ms, including the diagnostics poll)`);
        assert.ok(s.playing && s.audioAvailable, "playback continues with sound");
        const s2 = await app.waitFor(async () => {
          const x = await app.invoke("playback_state");
          return x.frame > s.frame + 5 ? x : null;
        }, "frames keep coming after the change");
        ctx.log(`    frames keep coming: ${s.frame} -> ${s2.frame}`);
      } finally {
        ps("set", original.id);
        await app.invoke("transport", { command: { kind: "pause" } }).catch(() => undefined);
      }
      const back = await app.waitFor(async () => {
        const d = await diag();
        return d.audioDevice === original.name ? d : null;
      }, "the default device restored", 5000, 50).catch(() => null);
      ctx.log(`    default device restored to "${original.name}"${back ? "" : " (the paused app had not moved yet)"}`);
    },
  },

  {
    name: "resilience: kill the app mid-session and relaunch; no edit is lost",
    async run(ctx) {
      let { app } = ctx;
      const { media } = ctx;
      await newProject(app, "Crash E2E");
      let view = await importWithButton(ctx, [media.video, media.audio]);
      const [clip] = mainClips(view);
      await clickClip(app, clip.id, 0.4);
      await app.click("split");
      await app.waitFor(async () => mainClips(await app.project()).length === 2, "the split");
      await app.find("inspector");
      await app.click("insp-duplicate");
      await app.waitFor(async () => mainClips(await app.project()).length === 3, "the duplicate");
      view = await app.project();
      const before = shape(view);
      const revs = revisionFiles(view.bundle).length;

      await ctx.kill(); // SIGKILL / TerminateProcess: no shutdown code runs
      assert.ok(fs.existsSync(path.join(view.bundle, ".lock.holder")), "the dead app left its lock behind");
      assert.equal(revisionFiles(view.bundle).length, revs, "every acknowledged edit is on disk");
      await ctx.relaunch();
      app = ctx.app;
      const after = shape(await openFromHome(app, "Crash E2E"));
      assert.deepEqual(after.items, before.items, "items survive a kill");
      assert.equal(after.rev, before.rev, "the same revision");
      // The project is writable again (the stale lock was taken over): an edit lands and is on disk.
      const last = mainClips(await app.project()).at(-1);
      await clickClip(app, last.id, 0.5);
      await app.click("insp-delete");
      await app.waitFor(async () => mainClips(await app.project()).length === 2, "an edit after the relaunch");
      assert.ok(revisionFiles(view.bundle).length > revs, "the edit is a new revision on disk");
      assert.ok(fs.existsSync(path.join(view.bundle, ".lock.holder")), "this app holds the lock now");
    },
  },
  {
    // add-viewer-interaction-and-text-fills groups 1-3 in the built app.
    name: "viewer: overlay lines up with the frame, click selects, a handle drag is one revision, guides, full screen, rates",
    async run(ctx) {
      const { app, media } = ctx;
      await newProject(app, "Viewer E2E");
      const view = await importWithButton(ctx, [media.video]);
      const [clip] = mainClips(view);
      const overlay = await app.find("viewer-overlay");

      // 2.1: the overlay covers the frame within 1 screen pixel (stream backend: the canvas; native: the viewer box).
      const backend = (await app.invoke("app_info")).viewerBackend;
      const frameEl = backend === "stream" ? await app.find("viewer-canvas") : await app.find("viewer-rect");
      const [o, f] = [await app.rect(overlay), await app.rect(frameEl)];
      const off = Math.max(
        Math.abs(o.x - f.x),
        Math.abs(o.y - f.y),
        Math.abs(o.x + o.width - (f.x + f.width)),
        Math.abs(o.y + o.height - (f.y + f.height)),
      );
      ctx.log(`    overlay vs frame (${backend}): ${off.toFixed(2)} px`);
      assert.ok(off <= 1, `overlay lines up with the frame within 1 px (off by ${off})`);

      // 1.3: a click on the picture selects the clip; the handles appear while paused.
      await app.clickAt(overlay, 0, 0);
      await app.waitFor(
        async () => (await (await app.find(`[data-testid="clip"][data-id="${clip.id}"]`)).getAttribute("class")).includes("selected"),
        "the clip to be selected by a click in the viewer",
      );
      await app.find("overlay-handles");

      // 2.2: scale it down with a corner handle, then move it: one revision each, and undo restores.
      // Revisions are counted in the history (revision numbers are not consecutive).
      const changes = async () => (await app.invoke("project_history")).length;
      const rev0 = await changes();
      await app.drag(await app.find("handle-scale-2"), -Math.round(o.width / 4), -Math.round(o.height / 4));
      await app.waitFor(async () => (await changes()) === rev0 + 1, "one revision for the scale drag");
      const scaled = (await detail(app, clip.id)).transform;
      assert.ok(scaled.scale < 0.8, `scaled down (${JSON.stringify(scaled)})`);
      const started = Date.now();
      await app.drag(overlay, Math.round(o.width / 8), 0);
      await app.waitFor(async () => (await changes()) === rev0 + 2, "one revision for the move");
      ctx.log(`    move drag to revision: ${Date.now() - started} ms (WebDriver pointer actions, 8 steps)`);
      const movedT = (await detail(app, clip.id)).transform;
      assert.ok(movedT.x > 50, `moved right (${JSON.stringify(movedT)})`);
      await app.click("undo");
      await app.waitFor(async () => ((await detail(app, clip.id)).transform?.x ?? 0) === (scaled.x ?? 0), "undo restores the position");

      const afterUndo = await changes();
      // Drag preview latency: a transient preview to the next presented frame.
      const presented = async () => (await app.invoke("diagnostics")).viewer.presentedFrames;
      const lat = [];
      for (const x of [100, -100, 200, -200, 0]) {
        const before = await presented();
        const t0 = Date.now();
        await app.invoke("viewer_preview", { preview: { itemId: clip.id, setJson: JSON.stringify({ transform: { ...scaled, x } }) } });
        await app.waitFor(async () => (await presented()) > before, "a preview frame", 10000, 5);
        lat.push(Date.now() - t0);
      }
      await app.invoke("viewer_preview", { preview: null });
      lat.sort((a, b) => a - b);
      ctx.log(`    drag preview to frame: median ${lat[2]} ms, max ${lat[4]} ms`);
      assert.equal(await changes(), afterUndo, "previews make no revision");

      // 3.1: guides are view state only.
      await app.click("guides-button");
      await app.click("guides-title");
      await app.select("guides-mask", "9:16");
      await app.find("guide-layer");
      await app.keys(Key.ESCAPE);
      assert.equal(await changes(), afterUndo, "guides change nothing in the project");

      // 3.3: full screen and back with Esc.
      await app.click("viewer-fullscreen");
      await app.waitFor(async () => (await (await app.find("viewer-area")).getAttribute("data-full")) === "true", "full screen");
      await app.find("fullscreen-controls");
      await sleep(500);
      const full = await app.rect(await app.find("viewer-area"));
      const win = await app.driver.executeScript("return { w: window.innerWidth, h: window.innerHeight };");
      assert.ok(full.width >= win.w - 1 && full.height >= win.h - 1, `the viewer fills the window (${JSON.stringify(full)} vs ${JSON.stringify(win)})`);
      await app.keys(Key.ESCAPE);
      await app.waitFor(async () => (await (await app.find("viewer-area")).getAttribute("data-full")) === "false", "back from full screen");
      await app.find("timeline");

      // 3.4: the rate menu sets 1.5x; 7x is refused with the supported rates.
      await app.click("rate-button");
      await app.click(`[data-testid="rate-item-1.5"]`);
      await app.waitFor(async () => (await app.invoke("playback_state")).rate === 1.5, "rate 1.5");
      // The 1.5x timing itself is measured on the simulated clock (crates/ove-playback/tests/player.rs): a debug build
      // composites far below real time, so wall-clock timing here would measure the compositor, not the rate.
      assert.equal((await app.invoke("playback_state")).rate, 1.5);
      await assert.rejects(
        app.invoke("transport", { command: { kind: "setRate", rate: 7 } }),
        /supported rates: 0.5, 1, 1.25, 1.5, 2/,
      );
      await app.click("rate-button");
      await app.click("rate-item-1");
    },
  },
  {
    name: "layout: at 1024x640 (the smallest window), 1280x800 and 1920x1080 nothing sticks out of its panel or overlaps; long install paths wrap",
    async run(ctx) {
      const { app } = ctx;
      const d = app.driver;
      const before = await d.manage().window().getRect();
      const problems = [];
      try {
        for (const [w, h] of [
          [1024, 640],
          [1280, 800],
          [1920, 1080],
        ]) {
          await d.manage().window().setRect({ width: w, height: h });
          await sleep(600);
          const check = async (where) => {
            await sleep(400);
            for (const p of await d.executeScript(LAYOUT_SCAN)) problems.push(`${w}x${h} ${where}: ${p}`);
          };
          await goHome(app);
          await app.click("nav-home");
          await check("Home");
          await app.click("nav-settings");
          await app.click("set-agents");
          // Installed copies run ove from a folder under AppData: a long path with no spaces or hyphens to break at.
          await app.waitFor(async () => !(await d.executeScript("return document.body.innerText.includes('Looking for assistants')")), "the assistants on this computer to be listed", 30000);
          await d.executeScript(LONG_PATHS);
          await check("Settings > Agents");
          await app.click("set-integrations");
          await app.find("integrations-section");
          await check("Settings > Integrations");
          await goHome(app);
          await app.click("nav-home");
          await app.click("home-blank");
          await app.find("editor");
          await importWithButton(ctx, [ctx.media.video]);
          if (!(await app.exists("chat"))) await app.click("toggle-chat");
          await check("editor with the chat");
          for (const r of ["media", "audio", "captions", "transcript", "text", "effects", "generate", "exports"]) {
            if (await app.exists(`rail-${r}`)) {
              await app.click(`rail-${r}`);
              await check(`${r} panel`);
            }
          }
        }
      } finally {
        await d.manage().window().setRect(before);
      }
      assert.deepEqual(problems, [], problems.join(String.fromCharCode(10)));
    },
  },
  {
    // add-audio-intelligence 5.1 and 5.2 (Windows halves) in the built app. The beat and denoise steps need their
    // models in the app's model store (OVE_MODELS_DIR) and say "skipped" without them; the sync steps always run.
    name: "audio intelligence: sync a camera and a drifting recorder, snap cuts to downbeats, denoise an interview at 70 and export it cleaned",
    timeoutMs: 30 * 60 * 1000,
    async run(ctx) {
      const { app } = ctx;
      const ffmpeg = process.env.OVE_FIXTURE_FFMPEG || which("ffmpeg");
      assert.ok(ffmpeg, "a full ffmpeg is needed to make the camera file: set OVE_FIXTURE_FFMPEG");
      const dir = path.join(ctx.work, "audio-intel");
      fs.mkdirSync(dir, { recursive: true });

      // 5.1. One talk, recorded by a camera that started 3.25 s late and by a recorder whose clock runs 100 ppm
      // fast, 8 minutes. Talk time s: the camera's file time is s − 3.25, the recorder's is s × k.
      const L = 480;
      const lead = 3.25;
      const k = 1 + 100e-6;
      const talk = speechLike(L + lead + 10, 7);
      const camSound = add(resampled(talk, L, 1, -lead), noise(L * RATE, 0.02, 3));
      const camera = videoWithSound(ffmpeg, writeWav(path.join(dir, "camera.wav"), camSound), path.join(dir, "Camera.mov"), L);
      const recLength = (L + lead + 5) * k;
      const recorder = writeWav(
        path.join(dir, "Recorder.wav"),
        add(resampled(talk, recLength, 1 / k, 0), noise(Math.round(recLength * RATE), 0.01, 4)),
      );
      await newProject(app, "Sync E2E");
      let view = await importWithButton(ctx, [camera, recorder]);
      // The camera's sound comes in as a linked audio item; it is the reference.
      const cam = view.items.find((i) => i.kind === "audio" && i.name.startsWith("Camera"));
      const rec = view.items.find((i) => i.kind === "audio" && i.name.startsWith("Recorder"));
      assert.ok(cam && rec, `the camera's sound and the recorder: ${JSON.stringify(view.items.map((i) => [i.kind, i.name]))}`);
      // The recorder on a track of its own (on the camera's track, sync refuses the overlap it would make).
      const withRec = await app.invoke("add_track", { kind: "audio", name: "Recorder" });
      const recTrack = withRec.tracks.find((t) => t.name === "Recorder");
      await app.invoke("update_item", {
        id: rec.id,
        setJson: JSON.stringify({ trackId: recTrack.id }),
        unset: [],
        summary: "recorder on its own track",
      });
      await app.waitFor(async () => (await app.project()).items.find((i) => i.id === rec.id)?.trackId === recTrack.id, "the recorder on its track");
      // Playback before the sync, for comparison with after it.
      const ps = () => app.invoke("playback_state");
      // Plays for `ms`, sampling the position every half second; returns the frames played.
      const presented = async () => (await app.invoke("diagnostics")).viewer.presentedFrames;
      const playFor = async (ms) => {
        const before = (await ps()).frame;
        const shown0 = await presented();
        await app.click("play");
        const samples = [];
        for (let t = 0; t < ms; t += 500) {
          await sleep(500);
          const p = await ps();
          samples.push(`${p.frame - before}${p.playing ? "" : "(paused)"}`);
        }
        const st = await ps();
        const shown = (await presented()) - shown0;
        await app.invoke("transport", { command: { kind: "pause" } });
        ctx.log(`    playback from frame ${before}: ${samples.join(" ")}; viewer presented ${shown} frames`);
        return st.frame - before;
      };
      // Seeks first, and the position settled there, then three seconds of play from it.
      const seekTo = async (frame) => {
        await app.invoke("transport", { command: { kind: "seekFrame", frame } });
        await app.waitFor(async () => Math.abs((await ps()).frame - frame) <= 1, `the playhead at frame ${frame}`);
      };
      await seekTo(0);
      const before = await playFor(3000);
      ctx.log(`    before the sync: ${before} frames in 3 s`);
      await clickClip(app, cam.id, 0.3);
      // On the clip's name strip: a click on its waveform selects that clip alone.
      const recEl = await app.find(`[data-testid="clip"][data-id="${rec.id}"]`);
      await ctrlClick(app, recEl, 0, -Math.round((await app.rect(recEl)).height / 2) + 4);
      await app.waitFor(async () => (await recEl.getAttribute("class")).includes("selected"), "the recorder added to the selection");
      await clipMenu(app, cam.id, "sync");
      const t0 = Date.now();
      const summaryEl = await app.find("sync-summary", 5 * 60 * 1000);
      const summary = (await app.textOf(summaryEl)).split("\n")[0];
      ctx.log(`    sync took ${((Date.now() - t0) / 1000).toFixed(1)} s: ${summary}`);
      assert.ok(summary.includes("Synchronised 1 of 1 item"), summary);
      const camD = await detail(app, cam.id);
      const recD = await detail(app, rec.id);
      // Talk time heard from each clip at timeline time T, and their difference.
      const errMs = (T) => (sourceAt(recD, T) / k - (sourceAt(camD, T) + lead)) * 1000;
      const head = Math.max(camD.startTime, recD.startTime) + 0.5;
      const tail = Math.min(camD.endTime, recD.endTime) - 0.5;
      const speed = recD.playbackSpeed ?? 1;
      ctx.log(
        `    camera ${camD.startTime.toFixed(3)}–${camD.endTime.toFixed(3)} s; recorder start ${recD.startTime.toFixed(4)} s, ` +
          `trim ${(recD.trimStart ?? 0).toFixed(4)} s, speed ${speed} (${((speed - 1) * 1e6).toFixed(1)} ppm; true +100 ppm)`,
      );
      ctx.log(`    offset error at the head ${errMs(head).toFixed(2)} ms, at the tail ${errMs(tail).toFixed(2)} ms`);
      assert.ok(Math.abs(errMs(head)) <= 1, `head error ${errMs(head)} ms`);
      assert.ok(Math.abs(errMs(tail)) <= 2, `tail error ${errMs(tail)} ms`);
      // Play across the start and the end.
      await seekTo(0);
      const startFrames = await playFor(6000);
      const st = await ps();
      await seekTo(Math.max(0, st.totalFrames - Math.round((st.frameRate ?? 30) * 8)));
      const endFrames = await playFor(6000);
      ctx.log(`    played ${startFrames} frames at the start and ${endFrames} at the end (audio output: ${st.audioAvailable})`);
      // The playhead moves across both ends. (Until 2026-12-03 it stopped after a few frames in the debug build: its
      // compositor is slower than real time and the player dropped every late frame; it now shows the newest frame
      // due.) The mix the playback hears is checked below, as export writes it.
      assert.ok(startFrames > 90 && endFrames > 90, `played ${startFrames} and ${endFrames} frames in 6 s`);
      await app.click("sync-summary-close");

      // Echo check on the synced mix as export writes it (the mixer playback uses): in the first and last 20 s, the
      // mix against the talk has one correlation peak, at lag 0; an echo would put a second peak 1–50 ms away.
      const mixOut = await exportAudio(ctx, "Sync E2E", "audio-wav-24-bit", "wav", "sync-mix.wav");
      const mix = readWav(mixOut.file);
      const left = mix.samples[0];
      const camD2 = await detail(app, cam.id);
      // The talk's own correlation (its voiced bursts repeat at their pitch period) is the reference: an echo adds a
      // peak above it.
      const echo = (from, to, sig = left) => {
        // Talk time at timeline time T is T − camera start + lead (camera trim 0).
        const shift = Math.round((lead - camD2.startTime) * RATE);
        const at = (i) => (sig === left ? left[i] : talk[i + shift]);
        const corr = (lag) => {
          let sum = 0;
          for (let i = Math.round(from * RATE); i < Math.round(to * RATE); i += 2) {
            const j = i + shift + lag;
            if (j >= 0 && j < talk.length) sum += at(i) * talk[j];
          }
          return sum;
        };
        const peak = corr(0);
        let worst = 0;
        let worstLag = 0;
        for (let lag = 48; lag <= 2400; lag += 12) {
          for (const l of [lag, -lag]) {
            const c = Math.abs(corr(l));
            if (c > worst) [worst, worstLag] = [c, l];
          }
        }
        let best = 0;
        for (let l = -3; l <= 3; l++) if (corr(l) > corr(best)) best = l;
        return { best, ratioDb: 20 * Math.log10(worst / Math.abs(peak)), worstMs: (worstLag / RATE) * 1000 };
      };
      const windows = [
        ["start", camD2.startTime + 1, camD2.startTime + 21],
        ["end", camD2.endTime - 21, camD2.endTime - 1],
      ];
      for (const [where, a, b] of windows) {
        const m = echo(a, b);
        const ref = echo(a, b, talk);
        ctx.log(
          `    exported mix at the ${where}: correlation peak at lag ${m.best} samples; strongest other peak 1–50 ms away ` +
            `${m.ratioDb.toFixed(1)} dB at ${m.worstMs.toFixed(1)} ms (the talk alone: ${ref.ratioDb.toFixed(1)} dB)`,
        );
        assert.ok(Math.abs(m.best) <= 1, `the mix lines up with the talk at the ${where}`);
        assert.ok(m.ratioDb <= ref.ratioDb + 1, `no echo in the mix at the ${where}`);
      }

      // 5.2, beats: a 120 BPM click track (downbeats every 2 s) and a 30 s clip cut in three; each clip's end is
      // dragged to just past a downbeat with "Snap to beats" on.
      if (!modelFiles("beat-this-small", ["beat_this_frontend.onnx", "beat_this_small0.onnx"])) {
        ctx.log("    beats: skipped (the beat model is not in OVE_MODELS_DIR)");
      } else {
        const music = writeWav(path.join(dir, "Music.wav"), add(clickTrack(40, 120), musicBed(40, 0.08)));
        const clip = videoWithSound(ffmpeg, null, path.join(dir, "Clip.mov"), 30);
        await newProject(app, "Beats E2E");
        view = await importWithButton(ctx, [clip, music]);
        const [first] = mainClips(view);
        await clickClip(app, first.id, 1 / 3);
        await app.click("split");
        const second = mainClips(
          await app.waitFor(async () => {
            const p = await app.project();
            return mainClips(p).length === 2 ? p : null;
          }, "the first split"),
        )[1];
        await clickClip(app, second.id, 0.5);
        await app.click("split");
        view = await app.waitFor(async () => {
          const p = await app.project();
          return mainClips(p).length === 3 ? p : null;
        }, "three clips");
        await app.click("snap-beats");
        await app.waitFor(async () => (await app.count("downbeat-mark")) > 0, "downbeat marks", 120000);
        const beats = await app.invoke("timeline_beats");
        const downbeats = beats.items.flatMap((b) => b.downbeats);
        ctx.log(`    ${downbeats.length} downbeats detected: ${downbeats.slice(0, 6).map((d) => d.toFixed(3)).join(", ")} …`);
        const landed = [];
        for (const c of mainClips(view)) {
          const el = await app.find(`[data-testid="clip"][data-id="${c.id}"]`);
          const pps = (await app.rect(el)).width / (c.end - c.start);
          const target = downbeats.filter((d) => d < c.end - 0.5 && d > c.start + 0.5).at(-1);
          assert.ok(target !== undefined, `a downbeat inside clip ${c.id}`);
          await clickClip(app, c.id, 0.5);
          const handle = await app.find(`[data-testid="clip"][data-id="${c.id}"] [data-testid="trim-end"]`);
          await app.drag(handle, Math.round((target + 0.12 - c.end) * pps), 0);
          const now = await app.waitFor(async () => {
            const it = (await app.project()).items.find((i) => i.id === c.id);
            return it && Math.abs(it.end - c.end) > 0.05 ? it : null;
          }, `clip ${c.id} trimmed`);
          landed.push(Math.abs(now.end - target));
          ctx.log(`    clip ${c.id}: end ${c.end.toFixed(3)} → ${now.end.toFixed(3)} s (downbeat ${target.toFixed(3)} s)`);
        }
        // Edit points sit on the frame grid: a snapped cut is the downbeat's frame, within half a frame of it (the drop
        // point was 0.12 s past it).
        const fps = (await app.invoke("playback_state")).frameRate ?? 30;
        assert.ok(landed.every((d) => d <= 0.5 / fps + 1e-6), `every cut on a downbeat's frame: ${landed}`);
      }

      // 5.2, denoise: a recorded voice in steady noise, denoise 70 in the Inspector, then a WAV export.
      if (!modelFiles("deepfilternet3", ["enc.onnx", "erb_dec.onnx", "df_dec.onnx"])) {
        ctx.log("    denoise: skipped (the speech clean-up model is not in OVE_MODELS_DIR)");
        return;
      }
      const voice = readWav(path.join(path.dirname(fileURLToPath(import.meta.url)), "fixtures", "speech.wav"));
      const rate = voice.rate;
      const v = voice.samples[0];
      const gap = 2 * rate;
      const x = new Float32Array(v.length * 2 + gap * 3);
      x.set(v, gap);
      x.set(v, gap * 2 + v.length);
      const steady = noise(x.length, 0.03, 9);
      for (let i = 0; i < x.length; i++) x[i] += steady[i];
      const interview = writeWav(path.join(dir, "Interview.wav"), x, rate);
      await newProject(app, "Denoise E2E");
      view = await importWithButton(ctx, [interview]);
      const item = view.items[0];
      await clickClip(app, item.id, 0.5);
      await app.click("insp-tab-audio");
      const tSet = Date.now();
      await app.setRange("insp-denoise", 70);
      await app.waitFor(async () => (await detail(app, item.id)).denoise === 70, "denoise 70 stored");
      const states = new Set();
      await app.waitFor(
        async () => {
          const chip = (await app.exists("denoise-chip")) ? await app.text("denoise-chip") : "";
          if (chip) states.add(chip.replace(/\d+%/, "N%"));
          return chip.startsWith("Cleaned sound ready");
        },
        "the cleaned sound",
        5 * 60 * 1000,
        200,
      );
      ctx.log(`    chip: ${[...states].join(" → ")} (${((Date.now() - tSet) / 1000).toFixed(1)} s after the slider)`);
      const out = await exportAudio(ctx, "Denoise E2E", "audio-wav-24-bit", "wav", "denoise-70.wav");
      const ex = readWav(out.file);
      const mono = ex.samples[0];
      const er = ex.rate;
      const noiseBefore = levelDb(x, 0.3, 1.7, rate);
      const noiseAfter = levelDb(mono, 0.3, 1.7, er);
      const speechBefore = levelDb(v, 0, v.length / rate, rate);
      const speechAfter = levelDb(mono, gap / rate, (gap + v.length) / rate, er);
      ctx.log(
        `    exported ${out.line}: noise-only part ${noiseBefore.toFixed(1)} → ${noiseAfter.toFixed(1)} dB ` +
          `(${(noiseBefore - noiseAfter).toFixed(1)} dB quieter), speech part ${speechAfter.toFixed(1)} dB (voice alone ${speechBefore.toFixed(1)} dB)`,
      );
      // Amount 70: the noise keeps 30 % of its level (−10.5 dB) when the model removes it fully.
      assert.ok(noiseBefore - noiseAfter >= 8, `the exported sound is cleaned: ${noiseBefore} → ${noiseAfter} dB`);
    },
  },

  {
    // add-audio-mixing-and-monitoring 7.1 and 7.2 (Windows halves) in the built app.
    name: "audio mixing: a long interview's waveform, gain line, volume keyframe, scrub, meters and ducking, each undone; -14 LUFS exports measured",
    timeoutMs: 40 * 60 * 1000,
    async run(ctx) {
      const { app } = ctx;
      const ffmpeg = process.env.OVE_FIXTURE_FFMPEG || which("ffmpeg");
      assert.ok(ffmpeg, "a full ffmpeg is needed to make the interview file: set OVE_FIXTURE_FFMPEG");
      const dir = path.join(ctx.work, "audio-mix");
      fs.mkdirSync(dir, { recursive: true });
      const minutes = 10;
      const L = minutes * 60;
      const talkWav = writeWav(path.join(dir, "interview.wav"), add(speechLike(L, 21), noise(L * RATE, 0.01, 5)));
      const interview = videoWithSound(ffmpeg, talkWav, path.join(dir, "Long interview.mov"), L);
      const music = writeWav(path.join(dir, "Music bed.wav"), musicBed(60, 0.3));
      const project = "Mixing E2E";
      await newProject(app, project);
      const tImport = Date.now();
      let view = await importWithButton(ctx, [interview, music]);
      const imported = Date.now();
      const talk = view.items.find((i) => i.kind === "audio" && i.name.startsWith("Long interview"));
      let bed = view.items.find((i) => i.kind === "audio" && i.name.startsWith("Music"));
      assert.ok(talk && bed, `the interview's sound and the music: ${JSON.stringify(view.items.map((i) => [i.kind, i.name]))}`);
      // The music lands after the interview on the Audio track; put it on a Music track under the start of the talk.
      const withMusic = await app.invoke("add_track", { kind: "audio", name: "Music" });
      const musicTrack = withMusic.tracks.find((t) => t.name === "Music");
      await app.invoke("update_item", {
        id: bed.id,
        setJson: JSON.stringify({ trackId: musicTrack.id, startTime: 0, endTime: bed.end - bed.start }),
        unset: [],
        summary: "music under the talk",
      });
      bed = (await app.project()).items.find((i) => i.id === bed.id);
      assert.equal(bed.trackId, musicTrack.id);
      const clipSel = (id) => `[data-testid="clip"][data-id="${id}"]`;
      const wave = await app.waitFor(
        async () => {
          const el = await app.find(`${clipSel(talk.id)} [data-testid="clip-audio"]`);
          return (await el.getAttribute("data-wave")) === "ready" ? el : null;
        },
        "the interview's waveform",
        3 * 60 * 1000,
        100,
      );
      const waveMs = Date.now() - imported;
      const cols = await (await app.find(`${clipSel(talk.id)} [data-testid="waveform"]`)).getAttribute("data-cols");
      ctx.log(`    ${minutes}-minute interview: imported in ${((imported - tImport) / 1000).toFixed(1)} s, waveform ${waveMs} ms after (${cols} columns)`);
      void wave;
      const timings = [];
      // Each gesture, then one undo, which must restore the state before it (one revision per gesture).
      const timed = async (what, act, check, undoCheck) => {
        const t = Date.now();
        await act();
        await app.waitFor(check, what, 30000, 50);
        const ms = Date.now() - t;
        const tu = Date.now();
        await app.click("undo");
        await app.waitFor(undoCheck, `one undo of ${what}`, 30000, 50);
        timings.push(`${what} ${ms} ms`);
        ctx.log(`    ${what}: ${ms} ms; one undo restored it in ${Date.now() - tu} ms`);
      };

      // Gain line: a drag down lowers the static volume.
      await clickClip(app, talk.id, 0.5);
      const hit = async () => app.find(`${clipSel(talk.id)} [data-testid="gain-hit"]`);
      await timed(
        "gain line drag",
        async () => app.drag(await hit(), 0, 14),
        async () => ((await detail(app, talk.id)).volume ?? 100) < 100,
        async () => ((await detail(app, talk.id)).volume ?? 100) === 100,
      );
      // Alt-click on the line adds a volume keyframe.
      const keys = async () => Number((await (await app.find(`${clipSel(talk.id)} [data-testid="gain-line"]`)).getAttribute("data-keys")) ?? 0);
      await timed(
        "volume keyframe (Alt-click)",
        // Alt-click a point on the line, a third of the way in (pointer events at the path's own coordinates: WebDriver's
        // Alt-click does not reach the page: on Windows the Alt key goes to the window's menu first).
        async () =>
          app.driver.executeScript(
            `const p = arguments[0];
             const pt = p.getPointAtLength(p.getTotalLength() / 3);
             const m = p.getScreenCTM();
             const x = m.a * pt.x + m.c * pt.y + m.e;
             const y = m.b * pt.x + m.d * pt.y + m.f;
             const o = { bubbles: true, cancelable: true, button: 0, altKey: true, clientX: x, clientY: y, pointerId: 1 };
             p.dispatchEvent(new PointerEvent("pointerdown", o));
             window.dispatchEvent(new PointerEvent("pointerup", o));`,
            await hit(),
          ),
        async () => (await keys()) === 1,
        async () => (await keys()) === 0,
      );

      // Scrub: drag along the ruler; each move asks for a grain of the mix at the new time.
      const ruler = await app.find("ruler");
      const tScrub = Date.now();
      await app.drag(ruler, 240, 0, { x: -200, y: 0 });
      ctx.log(`    scrub: a 240 px ruler drag in ${Date.now() - tScrub} ms; playhead now at frame ${(await app.invoke("playback_state")).frame}`);

      // Meters: play the interview and read the loudness readout. The meters measure the mix sent to the audio
      // output, so a computer with no output device (a CI runner) has nothing to meter: that part is skipped there.
      await app.invoke("transport", { command: { kind: "goToStart" } });
      await app.click("play");
      if ((await app.invoke("playback_state")).audioAvailable === false) {
        ctx.skip("the meters while playing (no audio output device on this computer; the meters read the mix sent to it)");
      } else {
        const momentary = await app.waitFor(
          async () => {
            const m = await app.text("meter-m");
            return /-?\d/.test(m) ? m : null;
          },
          "the meters to read",
          20000,
          100,
        );
        await sleep(1500);
        ctx.log(`    meters while playing: ${momentary}, then ${await app.text("meter-m")}, true peak ${await app.text("meter-tp")}`);
      }
      await app.invoke("transport", { command: { kind: "pause" } });

      // Ducking: the music bed on the Audio track goes down under the interview on Main.
      const points = async () => (await app.all(`${clipSel(bed.id)} [data-testid="gain-point"]`)).length;
      await timed(
        "duck music under dialogue",
        async () => {
          await app.click("rail-audio");
          await app.click("audio-duck-open");
          await app.find("duck-popover");
          await app.select("duck-music", bed.trackId);
          await app.select("duck-under", talk.trackId);
          await app.click("duck-apply");
          // No time budget for ducking: this waits for the level analysis of the 10-minute dialogue, which the
          // unoptimised debug build runs in about 110 s on the dev PC and more on a CI runner.
          await app.waitGone("duck-popover", 6 * 60 * 1000);
        },
        async () => (await points()) > 0,
        async () => (await points()) === 0,
      );
      ctx.log(`    7.1 timings: ${timings.join("; ")}`);

      // 7.2: a short timeline exported at −14 LUFS as MP4, WAV and m4a, each measured by `ove audio loudness` and
      // FFmpeg's ebur128.
      const shortTalk = videoWithSound(ffmpeg, writeWav(path.join(dir, "short.wav"), add(speechLike(30, 33), musicBed(30, 0.05))), path.join(dir, "Short talk.mov"), 30);
      const loud = "Loudness E2E";
      await newProject(app, loud);
      await importWithButton(ctx, [shortTalk]);
      const results = [];
      for (const [preset, ext] of [["youtube-1080p", "mp4"], ["audio-wav-24-bit", "wav"], ["audio-m4a", "m4a"]]) {
        const out = await exportAudio(ctx, loud, preset, ext, `loudness-14.${ext}`, -14);
        const ove = oveLoudness(ctx, loud, out.file);
        const ff = ebur128(out.file);
        const line =
          `${ext}: ove ${ove.integratedLufs?.toFixed(1)} LUFS / ${ove.truePeakDbtp?.toFixed(1)} dBTP, ` +
          `ffmpeg ${ff.lufs} LUFS / ${ff.truePeak} dBTP (${out.seconds.toFixed(1)} s)`;
        results.push(line);
        ctx.log(`    ${line}`);
        assert.ok(Math.abs(ove.integratedLufs + 14) <= 0.5, `${ext}: ${ove.integratedLufs} LUFS`);
        assert.ok(ff.lufs !== null && Math.abs(ff.lufs + 14) <= 0.5, `${ext}: ffmpeg ${ff.lufs} LUFS`);
        assert.ok(Math.abs(ove.integratedLufs - ff.lufs) <= 0.2, `${ext}: ove and ffmpeg agree`);
        // PCM keeps the limiter's ceiling exactly; a lossy codec may overshoot it a little.
        assert.ok(ove.truePeakDbtp <= (ext === "wav" ? -1.0 : -0.5), `${ext}: true peak ${ove.truePeakDbtp} dBTP`);
      }
    },
  },


  {
    // add-gpu-compositor-and-scopes 7.1a (Windows), with the 4.4 playback numbers and the 7.2 export timings of
    // this machine (the reference machines are not here, so 4.4 and 7.2 stay open).
    name: "gpu compositor: a 4-layer 1080p project plays on the GPU with grade and effects, a green screen keyed with the sampler, scopes read",
    timeoutMs: 40 * 60 * 1000,
    async run(ctx) {
      const { app } = ctx;
      const ffmpeg = process.env.OVE_FIXTURE_FFMPEG || which("ffmpeg");
      assert.ok(ffmpeg, "a full ffmpeg is needed to make the 1080p clips: set OVE_FIXTURE_FFMPEG");
      const dir = path.join(ctx.work, "gpu-compositor");
      fs.mkdirSync(dir, { recursive: true });
      const L = 64;
      const clip = (name, graph) => {
        const out = path.join(dir, name);
        if (!fs.existsSync(out)) {
          execFileSync(ffmpeg, ["-v", "error", "-y", "-f", "lavfi", "-i", graph, "-t", String(L), "-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p", out]);
        }
        return out;
      };
      const base = clip("Base 1080p.mp4", "testsrc2=s=1920x1080:r=30");
      const left = clip("Left 1080p.mp4", "mandelbrot=s=1920x1080:r=30");
      const right = clip("Right 1080p.mp4", "smptehdbars=s=1920x1080:r=30,hue=H=2*PI*t/8");
      // A green screen plate: the screen colour of the key's default, a moving subject in the middle.
      const plate = clip("Green plate 1080p.mp4", "color=c=0x1fb838:s=1920x1080:r=30[bg];testsrc=s=640x480:r=30[fg];[bg][fg]overlay=x='640+200*sin(t)':y=300");

      const project = "GPU compositor E2E";
      await newProject(app, project);
      // The app's own setting: GPU compositing on (restored at the end if a person had it off).
      const was = await app.invoke("compositing_status");
      await app.invoke("set_gpu_compositing", { enabled: true });
      const status = await app.waitFor(async () => {
        const s = await app.invoke("compositing_status");
        // The app composites on the CPU when the computer has no GPU or only a software one (a CI runner's WARP):
        // there is no GPU compositor to check.
        const noGpu = s.backend === "cpu" && /only a software GPU|no GPU/.test(s.reason);
        return s.backend === "gpu" || noGpu ? s : null;
      }, "the GPU compositor to pass its self-test", 60000);
      if (status.backend !== "gpu") {
        ctx.skip(`the whole flow: ${status.reason}`);
        if (!was.gpuEnabled) await app.invoke("set_gpu_compositing", { enabled: false });
        return;
      }
      ctx.log(`    compositor: ${status.backend} (${status.adapter ?? "?"}): ${status.reason}`);
      try {
        let view = await importWithButton(ctx, [base, left, right, plate]);
        const byName = (n) => view.items.find((i) => i.kind === "video" && i.name.startsWith(n));
        const [b, l, r, k] = ["Base", "Left", "Right", "Green plate"].map(byName);
        assert.ok(b && l && r && k, `four clips: ${JSON.stringify(view.items.map((i) => [i.kind, i.name]))}`);
        // Four layers at 0 s: tracks added later are drawn on top (the plate last, on top of everything).
        const edits = [];
        for (const [item, track, fields] of [
          [l, "Layer 2", { transform: { x: -480, y: -270, scale: 0.5, rotation: 0 }, effects: [{ id: "fx-tilt", type: "tilt-shift", intensity: 60 }] }],
          [r, "Layer 3", { transform: { x: 480, y: 270, scale: 0.5, rotation: 3 }, effects: [{ id: "fx-vhs", type: "vhs" }], gaussianBlur: 4 }],
          [k, "Key", {}],
        ]) {
          const v = await app.invoke("add_track", { kind: "video", name: track });
          const t = v.tracks.find((x) => x.name === track);
          edits.push({ id: item.id, set: { trackId: t.id, startTime: 0, endTime: L - 2, ...fields } });
        }
        edits.push({
          id: b.id,
          set: { startTime: 0, endTime: L - 2, colorGrading: { exposure: 0.2, contrast: 0.15, saturation: 0.3, temperature: -0.2 } },
        });
        await app.invoke("update_items", { editsJson: JSON.stringify(edits), summary: "four layers" });
        view = await app.project();
        assert.equal(view.items.filter((i) => i.kind === "video" && i.start === 0).length, 4, "four layers at 0 s");

        // The key: the chroma key from the Effects panel on the plate, then its colour sampled in the viewer.
        await clickClip(app, k.id, 0.1);
        await app.click("rail-effects");
        await app.click("effect-chroma-key-clip");
        await app.waitFor(async () => ((await detail(app, k.id)).effects ?? []).some((e) => e.type === "chroma-key"), "the chroma key on the plate");
        await clickClip(app, k.id, 0.1);
        await app.click("insp-tab-effects");
        // History entries, not `rev` (a time stamp).
        const revBefore = (await app.invoke("project_history")).length;
        await app.click("fx-key-sample");
        const sampler = await app.find("key-sampler");
        const sr = await app.rect(sampler);
        // A point near the top left of the frame: screen, not subject.
        await app.clickAt(sampler, Math.round(-sr.width * 0.4), Math.round(-sr.height * 0.4));
        const keyed = await app.waitFor(async () => {
          const e = ((await detail(app, k.id)).effects ?? []).find((x) => x.type === "chroma-key");
          const c = e?.keyColor ?? e?.params?.keyColor;
          return Array.isArray(c) ? c : null;
        }, "the sampled key colour", 30000);
        const rev = (await app.invoke("project_history")).length;
        ctx.log(`    sampled key colour ${keyed.map((x) => x.toFixed(3)).join(", ")} (history ${revBefore} -> ${rev} entries)`);
        assert.equal(rev, revBefore + 1, "one revision for the sample");
        // The plate is untagged H.264, decoded as BT.709, so the green is not exactly the generator's value.
        assert.ok(keyed[1] > keyed[0] + 0.3 && keyed[1] > keyed[2] + 0.3, `the screen's green: ${keyed}`);
        if (await app.exists("key-sampler")) await app.click("key-sampler-cancel");

        // Scopes from the colour tab, then 60 s of playback.
        await clickClip(app, b.id, 0.05);
        await app.click("insp-tab-color");
        await app.find("scopes-live");
        await app.invoke("transport", { command: { kind: "goToStart" } });
        const before = await app.invoke("diagnostics");
        const seq = async () => Number((await (await app.find("scope-canvas")).getAttribute("data-seq")) || -1);
        const t0 = Date.now();
        await app.click("play");
        const s0 = await app.waitFor(async () => ((await seq()) >= 0 ? seq() : null), "a waveform from playback", 20000, 100);
        await sleep(2000);
        const s1 = await seq();
        await app.click("scope-vectorscope");
        await sleep(1000);
        const s2 = await seq();
        await sleep(57000);
        await app.invoke("transport", { command: { kind: "pause" } });
        const played = (Date.now() - t0) / 1000;
        const after = await app.invoke("diagnostics");
        const dropped = after.droppedFrames - before.droppedFrames;
        const presented = after.viewer.presentedFrames - before.viewer.presentedFrames;
        ctx.log(`    scopes: waveform frames ${s0} -> ${s1} in 2 s, vectorscope ${s2}`);
        ctx.log(`    played ${played.toFixed(1)} s: ${presented} frames presented, ${dropped} dropped; ${after.decodePath}; viewer ${after.viewer.frameWidth}x${after.viewer.frameHeight}`);
        // Playback problems are collected so the export timings below still run; the flow fails at the end.
        const problems = [];
        if (!(s1 > s0 && s2 > s1)) problems.push(`the scopes did not follow playback (${s0}, ${s1}, ${s2})`);
        assert.ok(/GPU/.test(after.decodePath), `the timeline compositor runs on the GPU: ${after.decodePath}`);
        assert.equal(after.viewer.frameHeight, 1080, "the GPU preview composites 1080 lines");
        if (dropped !== 0) problems.push(`${dropped} dropped frames, ${presented} presented`);
        assert.equal(await app.count("region-error"), 0);

        // 7.2 timings on this machine: a 10 s 4K export with each backend, and how alike the two files are.
        const short = (await app.project()).items.filter((i) => i.start === 0 && i.kind === "video").map((i) => ({ id: i.id, set: { endTime: 10 } }));
        await app.invoke("update_items", { editsJson: JSON.stringify(short), summary: "ten seconds" });
        const gpu = await exportWithPreset(ctx, project, "youtube-4k", "mp4", "gpu-4k.mp4", 20 * 60 * 1000);
        await app.invoke("set_gpu_compositing", { enabled: false });
        await app.waitFor(async () => ((await app.invoke("compositing_status")).backend === "cpu" ? true : null), "the CPU compositor", 30000);
        const cpu = await exportWithPreset(ctx, project, "youtube-4k", "mp4", "cpu-4k.mp4", 40 * 60 * 1000);
        const [gs, cs] = [secondsIn(gpu.line), secondsIn(cpu.line)];
        const same = ssim(gpu.file, cpu.file, 0, 10);
        ctx.log(`    4K export of 10 s: GPU ${gs} s (${(10 / gs).toFixed(2)}x realtime), CPU ${cs} s (${(10 / cs).toFixed(2)}x); SSIM GPU vs CPU ${same.toFixed(5)}`);
        assert.ok(same > 0.99, `the GPU and CPU files show the same picture (SSIM ${same})`);
        assert.deepEqual(problems, [], "playback on the GPU compositor");
      } finally {
        await app.invoke("set_gpu_compositing", { enabled: was.gpuEnabled !== false });
      }
    },
  },

  {
    // add-gpu-compositor-and-scopes, Results "Preview and export performance": the timeline preview of a 4K clip,
    // parked after 10 s idle (decoders closed), plays again without dropping frames from 1 s after the resume.
    name: "idle park resume: a 4K timeline preview parked after 10 s idle plays without drops from 1 s after resume",
    timeoutMs: 10 * 60 * 1000,
    async run(ctx) {
      const { app } = ctx;
      const ffmpeg = process.env.OVE_FIXTURE_FFMPEG || which("ffmpeg");
      assert.ok(ffmpeg, "a full ffmpeg is needed to make the 4K clip: set OVE_FIXTURE_FFMPEG");
      const dir = path.join(ctx.work, "idle-park");
      fs.mkdirSync(dir, { recursive: true });
      // 4K60 with a 2 s keyframe interval, as cameras record; the timeline plays it at 30 fps.
      const clip = path.join(dir, "UHD 4K60.mp4");
      if (!fs.existsSync(clip)) {
        execFileSync(ffmpeg, ["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=3840x2160:r=60", "-t", "24", "-c:v", "libx264", "-preset", "veryfast", "-g", "120", "-pix_fmt", "yuv420p", clip]);
      }
      await newProject(app, "Idle park E2E");
      const view = await importWithButton(ctx, [clip]);
      assert.ok(view.items.some((i) => i.kind === "video"), "the clip is on the timeline");
      const rounds = [];
      for (const at of [2, 8, 14]) {
        await app.invoke("transport", { command: { kind: "seekFrame", frame: at * 30 } });
        // Left alone past the park timeout (10 s); the log says when it parked.
        const parkedBefore = logRecords(app.info.logDir).filter((r) => /timeline preview parked/.test(r)).length;
        await app.waitFor(
          async () => (logRecords(app.info.logDir).filter((r) => /timeline preview parked/.test(r)).length > parkedBefore ? true : null),
          "the idle preview to park",
          30000,
          500,
        );
        const d0 = await app.invoke("diagnostics");
        await app.click("play");
        await sleep(1000);
        const d1 = await app.invoke("diagnostics");
        await sleep(6000);
        const d2 = await app.invoke("diagnostics");
        await app.invoke("transport", { command: { kind: "pause" } });
        const first = d1.droppedFrames - d0.droppedFrames;
        const after = d2.droppedFrames - d1.droppedFrames;
        const shown = d2.viewer.presentedFrames - d1.viewer.presentedFrames;
        rounds.push({ at, first, after, shown, av: d2.avOffsetMs });
        ctx.log(`    resume at ${at} s: dropped ${first} in the first second, ${after} from 1 s to 7 s (${shown} presented); A/V offset ${d2.avOffsetMs ?? "?"} ms; ${d2.decodePath}`);
      }
      const resumes = logRecords(app.info.logDir).filter((r) => /resumed: (first frame|playing)/.test(r));
      for (const r of resumes.slice(-6)) ctx.log(`    ${r.replace(/^.*?(timeline preview resumed)/, "$1").slice(0, 120)}`);
      // Every round resumed and presented frames; the no-drop budget is for a computer with a GPU (4K on the CPU
      // compositor of a CI runner cannot keep 30 frames a second).
      assert.ok(rounds.every((r) => r.shown > 0), `frames presented after each resume: ${JSON.stringify(rounds)}`);
      const hw = await hardwareGpu(app);
      if (!hw.gpu) {
        ctx.skip(`the no-drop and 30 frames a second budget after a resume (${hw.reason})`);
        return;
      }
      assert.deepEqual(rounds.filter((r) => r.after !== 0), [], "no frame dropped from 1 s after a resume");
      assert.ok(rounds.every((r) => r.shown >= 170), `about 30 frames a second presented: ${JSON.stringify(rounds)}`);
    },
  },

  {
    // add-markers-keyframe-lanes-and-versions 5.1a (Windows).
    name: "markers, lanes, versions: an MCP agent's marker review round trip, keyframe lane edits, a version saved and restored, agent-only undo; one undo step each",
    timeoutMs: 10 * 60 * 1000,
    async run(ctx) {
      const { app, media } = ctx;
      const project = "Review E2E";
      await newProject(app, project);
      let view = await importWithButton(ctx, [media.video]);
      const [clip0] = mainClips(view);
      const rev = async () => (await app.invoke("project_history")).length;
      const markers = async () => app.all('[data-testid="marker"]');

      // The person adds a marker with Alt+M; one undo removes it, one redo brings it back.
      await clickClip(app, clip0.id, 0.3);
      let r0 = await rev();
      // Add marker is Alt+M (the default keymap); WebDriver's Alt goes to the window menu on Windows, so the key event
      // is dispatched in the page, where the app's keymap listens.
      await app.driver.executeScript(
        `const o = { key: "m", code: "KeyM", altKey: true, bubbles: true, cancelable: true };
         (document.activeElement || document.body).dispatchEvent(new KeyboardEvent("keydown", o));
         (document.activeElement || document.body).dispatchEvent(new KeyboardEvent("keyup", o));`,
      );
      await app.waitFor(async () => (await markers()).length === 1, "a marker from Alt+M");
      assert.equal(await rev(), r0 + 1, "Alt+M is one revision");
      await app.click("undo");
      await app.waitFor(async () => (await markers()).length === 0, "one undo removes it");
      await app.click("redo");
      await app.waitFor(async () => (await markers()).length === 1, "redo restores it");

      // An MCP agent reviews: it reads the marker, looks, marks it for review; resolving is the person's.
      const mcp = startMcp(ctx, ["--project", project, "--turn", "e2e-review"]);
      let markerId;
      try {
        await mcp.request("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "e2e-reviewer", version: "1.0" } });
        const list = (await mcp.call("list_markers", {})).structuredContent;
        const all = list.markers ?? list;
        assert.equal(all.length, 1, JSON.stringify(list));
        markerId = all[0].id;
        await mcp.call("add_marker", { at: 1.0, name: "Agent: check the colour", status: "open" });
        const up = await mcp.call("update_marker", { id: markerId, status: "review", note: "looked at it; ready for review" });
        assert.equal(up.isError, false, JSON.stringify(up));
        const refused = await mcp.call("update_marker", { id: markerId, status: "resolved" });
        assert.equal(refused.isError, true, "an agent may not resolve");
        ctx.log(`    agent resolve refused: ${JSON.stringify(refused.structuredContent ?? refused.content).slice(0, 160)}`);
        // A keyframe edit by the agent, then its agent-only undo; the person's marker edits stay.
        await mcp.call("edit_keyframes", { item: clip0.id, property: "opacity", set: [{ time: 0, value: 1 }, { time: 1, value: 0.5 }] });
        await app.waitFor(async () => (await markers()).length === 2, "the agent's marker in the app");
        const undo = await mcp.call("undo_my_changes", {});
        assert.equal(undo.isError, false, JSON.stringify(undo));
        ctx.log(`    agent-only undo: ${JSON.stringify(undo.structuredContent).slice(0, 200)}`);
      } finally {
        mcp.close();
      }
      // The agent's own changes are gone (its marker, status change and keyframes); the person's marker remains.
      await app.waitFor(async () => (await markers()).length === 1, "the agent's marker undone");
      const tracks = (await detail(app, clip0.id)).keyframeTracks ?? [];
      assert.ok(!tracks.some((t) => t.property === "opacity" && (t.keyframes ?? []).length), "the agent's keyframes undone");

      // The person resolves the marker in the popover: one revision.
      const m = (await markers())[0];
      await app.clickAt(m, 0, 0);
      await app.find("marker-popover");
      r0 = await rev();
      await app.select("marker-status", "resolved");
      await app.click("marker-save");
      await app.waitGone("marker-popover");
      assert.equal(await rev(), r0 + 1, "resolving is one revision");

      // Keyframe lanes: Alt-click adds an opacity keyframe, Delete removes it; one revision each.
      {
        await app.invoke("update_item", {
          id: clip0.id,
          setJson: JSON.stringify({ keyframeTracks: [{ property: "opacity", keyframes: [{ time: 0, value: 1 }, { time: 2, value: 0.4 }] }] }),
          unset: [],
          summary: "opacity keyframes",
        });
      }
      const trackName = (await app.project()).tracks.find((t) => t.id === clip0.trackId).name;
      await app.click(`kf-toggle-${trackName}`);
      await app.find("kf-lanes");
      const diamonds = async () => app.all('[data-testid="kf-diamond"]');
      const n0 = (await diamonds()).length;
      r0 = await rev();
      const lane = await app.find("kf-body-opacity");
      // Alt-click halfway between the keyframes at 0 s and 2 s (inside the clip), at the lane's middle.
      const [k0, k2] = (await diamonds()).slice(0, 2);
      await app.driver.executeScript(
        `const [el, a, b] = arguments; const r = el.getBoundingClientRect();
         const ra = a.getBoundingClientRect(), rb = b.getBoundingClientRect();
         const x = (ra.left + ra.width / 2 + rb.left + rb.width / 2) / 2;
         const o = { bubbles: true, cancelable: true, button: 0, altKey: true, clientX: x, clientY: r.top + r.height / 2, pointerId: 1 };
         el.dispatchEvent(new PointerEvent("pointerdown", o)); window.dispatchEvent(new PointerEvent("pointerup", o));`,
        lane,
        k0,
        k2,
      );
      await app.waitFor(async () => (await diamonds()).length === n0 + 1, "Alt-click adds a keyframe");
      assert.equal(await rev(), r0 + 1, "the lane add is one revision");
      const d = (await diamonds())[1];
      await app.driver.executeScript(
        `arguments[0].focus(); arguments[0].dispatchEvent(new KeyboardEvent("keydown", { key: "Delete", bubbles: true }));`,
        d,
      );
      await app.waitFor(async () => (await diamonds()).length === n0, "Delete removes it");
      assert.equal(await rev(), r0 + 2, "the delete is one revision");

      // Versions: save one, change the timeline, restore it from History; one revision.
      await app.click("history");
      await app.find("versions");
      await app.replaceText(await app.find("version-name"), "before trim");
      await app.click("version-save");
      await app.waitFor(async () => (await app.textOf(await app.find("version-row"))).includes("before trim"), "the version listed");
      const items = async () => JSON.stringify(shape(await app.project()).items);
      const kept = await items();
      await app.invoke("update_item", { id: clip0.id, setJson: JSON.stringify({ endTime: clip0.end - 1 }), unset: [], summary: "trim" });
      r0 = await rev();
      await app.click("version-restore");
      if (await app.exists("confirm-ok")) await app.click("confirm-ok");
      await app.waitFor(async () => (await items()) === kept, "the version restored");
      assert.equal(await rev(), r0 + 1, "a restore is one revision");
      await (await app.find('[data-testid="history-panel"] button[aria-label="Close"]')).click();
      await app.waitGone("history-panel");
      await app.click("undo");
      await app.waitFor(async () => (await items()) !== kept, "one undo takes the restore back");
    },
  },
];
