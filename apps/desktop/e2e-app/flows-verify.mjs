// Integration checks run in the built app on Windows (batch B8c): background tasks 7.1a-7.3a, model runtime 5.1a/5.2a,
// speakers and caption tools 4.1a-4.3, timelines 5.1a/5.2, packaging 5.2a, and the agent checks that need a real
// agent. They run like the other flows (run.mjs; `--only <part of a name>`); numbers are logged and kept in
// summary.json. Test media is made with the fixture FFmpeg (OVE_FIXTURE_FFMPEG) and kept in OVE_E2E_CACHE
// (default <tmp>/ove-e2e-cache) between runs.
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import readline from "node:readline";

import { FLOWS } from "./flows.mjs";
import { Key, sleep } from "./lib/session.mjs";
import { WINDOWS, appPids, ensureModels, hardwareGpu, makeSpeech, ssim, which } from "./lib/support.mjs";

const CACHE = process.env.OVE_E2E_CACHE ?? path.join(os.tmpdir(), "ove-e2e-cache");
const FFMPEG = process.env.OVE_FIXTURE_FFMPEG ?? "ffmpeg";

// ---------------------------------------------------------------------------------------------------------------
// Shared steps

/** Runs the fixture FFmpeg once for `out` (kept in the cache between runs). */
function made(name, args, timeout = 15 * 60 * 1000) {
  fs.mkdirSync(CACHE, { recursive: true });
  const out = path.join(CACHE, name);
  if (fs.existsSync(out)) return out;
  const tmp = `${out}.part${path.extname(out)}`;
  const r = spawnSync(FFMPEG, ["-loglevel", "error", "-y", ...args, tmp], { encoding: "utf8", timeout });
  assert.equal(r.status, 0, `${name} could not be made: ${r.stderr}`);
  fs.renameSync(tmp, out);
  return out;
}

/** A 3840x2160 30 fps HEVC Main 10 clip (10-bit 4:2:0, keyframe every 2 s) with a tone, `seconds` long. */
function uhd10(seconds, variant = 0) {
  return made(`uhd10-${seconds}s-${variant}.mp4`, [
    "-f", "lavfi", "-i", `testsrc2=s=3840x2160:r=30:d=${seconds},hue=h=${variant * 37}`,
    "-f", "lavfi", "-i", `sine=frequency=${440 + variant * 20}:sample_rate=48000:duration=${seconds}`,
    "-c:v", "libx265", "-preset", "ultrafast", "-x265-params", "log-level=error:keyint=60",
    "-pix_fmt", "yuv420p10le", "-tag:v", "hvc1", "-c:a", "aac", "-shortest",
  ]);
}

/** An `ove mcp` session over stdio (JSON-RPC, one message per line), as an external agent runs it. */
function startMcp(ctx, args = []) {
  const child = spawn(ctx.ove, ["--library", ctx.library, "mcp", ...args], { env: ctx.env, stdio: ["pipe", "pipe", "ignore"] });
  const lines = readline.createInterface({ input: child.stdout });
  const waiting = new Map();
  lines.on("line", (l) => {
    const m = JSON.parse(l);
    const w = waiting.get(m.id);
    if (!w) return;
    waiting.delete(m.id);
    if (m.error) w.reject(new Error(JSON.stringify(m.error)));
    else w.resolve(m.result);
  });
  let id = 0;
  const request = (method, params) =>
    new Promise((resolve, reject) => {
      id += 1;
      waiting.set(id, { resolve, reject });
      child.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", id, method, params })}\n`);
    });
  return {
    async init(name = "e2e agent") {
      await request("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name, version: "1" } });
      child.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", method: "notifications/initialized" })}\n`);
    },
    request,
    /** Runs a tool; a tool error throws with its text. */
    async call(name, a = {}) {
      const r = await request("tools/call", { name, arguments: a });
      if (r.isError) throw new Error(`${name}: ${JSON.stringify(r.structuredContent ?? r.content).slice(0, 400)}`);
      return r.structuredContent ?? r.content;
    },
    /** Runs a tool and returns its whole result, errors included. */
    raw: (name, a = {}) => request("tools/call", { name, arguments: a }),
    close: () => {
      child.stdin.end();
      child.kill();
    },
  };
}

async function goHome(app) {
  if (await app.exists("go-home")) await app.click("go-home");
  await app.find("home");
}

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
  return app.waitFor(async () => {
    const p = await app.project();
    return p && p.name === name ? p : null;
  }, "the native project to have the new name");
}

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
  }, `${name} to open`, 60000);
}

/** Imports files with the Media panel's Import button (the open dialog is answered by OVE_E2E_DIALOGS). */
/** The app under test is a release build. */
const release = (ctx) => /[\\/]release[\\/]/i.test(ctx.appPath);

async function importWithButton(ctx, files, timeout = 120000) {
  const { app } = ctx;
  const before = (await app.project()).media.length;
  if (release(ctx)) {
    // Release builds show the real open dialog (scripted dialogs are a debug-build feature): import through the
    // command the dialog's answer goes to.
    await app.invoke("import_media", { paths: files });
  } else {
    fs.writeFileSync(path.join(ctx.dialogs, "open.txt"), files.join("\n"));
    if (!(await app.exists("import"))) await app.click("rail-media");
    await app.click("import");
  }
  const view = await app.waitFor(
    async () => {
      const p = await app.project();
      return p.media.length >= before + files.length ? p : null;
    },
    `${files.length} file(s) to be imported`,
    timeout,
    250,
  );
  fs.rmSync(path.join(ctx.dialogs, "open.txt"), { force: true });
  return view;
}

/** Background tasks that are not finished. */
async function openTasks(app) {
  const v = await app.invoke("list_tasks");
  return v.tasks.filter((t) => ["queued", "running", "paused"].includes(t.state));
}

/** Waits until the background queue is empty; returns the seconds it took. */
async function queueEmpty(app, what, timeout = 20 * 60 * 1000) {
  const t0 = Date.now();
  await app.waitFor(async () => (await openTasks(app)).length === 0, what, timeout, 500);
  return (Date.now() - t0) / 1000;
}

const diag = async (app) => {
  const d = await app.invoke("diagnostics");
  return { dropped: d.droppedFrames ?? 0, presented: d.viewer?.presentedFrames ?? 0 };
};

/** Plays the timeline from the start for `ms`; `during` runs every 500 ms meanwhile. Returns presented and dropped. */
async function playFor(app, ms, during = null) {
  await app.invoke("transport", { command: { kind: "goToStart" } });
  await sleep(1500);
  const a = await diag(app);
  await app.invoke("transport", { command: { kind: "play" } });
  const t0 = Date.now();
  // The player's dropped-frame count starts again when a new player is made (a new source); add up what each counted.
  let last = (await diag(app)).dropped;
  let dropped = last >= a.dropped ? last - a.dropped : last;
  const count = (d) => {
    dropped += d >= last ? d - last : d;
    last = d;
  };
  while (Date.now() - t0 < ms) {
    await sleep(500);
    count((await diag(app)).dropped);
    if (during) await during();
  }
  const s = await app.invoke("playback_state");
  await app.invoke("transport", { command: { kind: "pause" } });
  const b = await diag(app);
  count(b.dropped);
  return { seconds: (Date.now() - t0) / 1000, frame: s.frame, presented: b.presented - a.presented, dropped };
}

/** Private working set (Task Manager's "Memory") of a process, in MB. Windows only. */
function privateMb(pid) {
  const ps = `(Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess=${pid}").WorkingSetPrivate`;
  const r = spawnSync("powershell", ["-NoProfile", "-NonInteractive", "-Command", ps], { encoding: "utf8" });
  const n = Number((r.stdout ?? "").trim());
  return Number.isFinite(n) && n > 0 ? Math.round((n / 1048576) * 10) / 10 : null;
}

/** Processes started by `parent` (direct children) as [{pid, name}]. Windows only. */
function children(parent) {
  const ps = `Get-CimInstance Win32_Process -Filter "ParentProcessId=${parent}" | ForEach-Object { "$($_.ProcessId)|$($_.Name)" }`;
  const r = spawnSync("powershell", ["-NoProfile", "-NonInteractive", "-Command", ps], { encoding: "utf8" });
  return (r.stdout ?? "")
    .split(/\r?\n/)
    .map((l) => l.trim().split("|"))
    .filter(([pid]) => pid)
    .map(([pid, name]) => ({ pid: Number(pid), name }));
}

/** Files under `dir` with their modification times. */
function filesIn(dir) {
  if (!fs.existsSync(dir)) return {};
  const out = {};
  for (const f of fs.readdirSync(dir, { recursive: true }).map(String)) {
    const p = path.join(dir, f);
    const st = fs.statSync(p);
    if (st.isFile()) out[f] = st.mtimeMs;
  }
  return out;
}

/** The derived data of a project bundle: thumbnails, skim sheets and proxies with their times. */
function derived(bundle) {
  return {
    thumbs: filesIn(path.join(bundle, "cache", "thumbs")),
    skim: filesIn(path.join(bundle, "cache", "skim")),
    proxies: filesIn(path.join(bundle, "proxies")),
  };
}

const sameFiles = (a, b) => JSON.stringify(a) === JSON.stringify(b);

/** Keeps a P3 captions job on `items` going: starts one whenever none is queued, running or paused. */
function captionsLoop(app, items, model) {
  let started = 0;
  const states = { running: 0, paused: 0, queued: 0, none: 0 };
  return {
    states,
    get started() {
      return started;
    },
    async tick() {
      const caps = (await openTasks(app)).filter((t) => t.kind === "captions");
      if (caps.length) {
        for (const t of caps) states[t.state] = (states[t.state] ?? 0) + 1;
        return;
      }
      states.none += 1;
      await app.invoke("auto_caption", { request: { itemIds: items, language: "en", model, presetId: null, replace: true, limits: null } });
      started += 1;
    },
  };
}

/** A speech model on disk for the captions job (the e2e model cache); tiny downloads (77 MB) when none is. */
/**
 * Burns a subtitle file onto a black video with FFmpeg's `subtitles` filter (libass) at 25 fps and reads every frame
 * back as grey pixels. Returns the cues whose middle frame shows no text and the gap frames (no cue at that time,
 * more than 10 ms from any cue edge, since libass keeps centisecond times) that show text.
 */
function burnGaps(dir, name, cues, fps = 25, [w, h] = [256, 144]) {
  const end = Math.ceil(Math.max(...cues.map((c) => c.end)) + 1);
  const r = spawnSync(
    FFMPEG,
    ["-v", "error", "-f", "lavfi", "-i", `color=c=black:s=${w}x${h}:r=${fps}:d=${end}`, "-vf", `subtitles=${name}`, "-f", "rawvideo", "-pix_fmt", "gray", "-"],
    { cwd: dir, maxBuffer: 1024 * 1024 * 1024 },
  );
  assert.equal(r.status, 0, `${name}: ${r.stderr}`);
  const size = w * h;
  const frames = Math.floor(r.stdout.length / size);
  const lit = (i) => {
    let n = 0;
    for (let k = i * size; k < (i + 1) * size; k++) if (r.stdout[k] > 60) n++;
    return n;
  };
  const cuesWithoutText = cues
    .map((c, n) => ({ n, frame: Math.floor(((c.start + c.end) / 2) * fps) }))
    .filter(({ frame }) => frame >= frames || lit(frame) === 0)
    .map(({ n }) => n);
  const gapFramesWithText = [];
  let gapFrames = 0;
  for (let i = 0; i < frames; i++) {
    const t = i / fps;
    if (cues.some((c) => t >= c.start - 0.01 && t < c.end + 0.01)) continue;
    gapFrames++;
    if (lit(i) > 0) gapFramesWithText.push(Math.round(t * 1000) / 1000);
  }
  return { frames, cues: cues.length, gapFrames, cuesWithoutText, gapFramesWithText };
}

async function speechModel(app) {
  const models = await app.invoke("caption_models");
  return models.find((m) => m.installed && m.id === "base")?.id ?? models.find((m) => m.installed)?.id ?? "tiny";
}

/** 200 test files in the cache: 190 small H.264 files with sound and 10 4K 10-bit HEVC files (these need proxies),
  each with its own picture (its own content id). Returns their paths, sorted. */
function bulkFiles() {
  const src = path.join(CACHE, "bulk200");
  fs.mkdirSync(src, { recursive: true });
  for (let i = 0; i < 200; i++) {
    const big = i % 20 === 7;
    const out = path.join(src, big ? `uhd10-${String(i).padStart(3, "0")}.mp4` : `clip-${String(i).padStart(3, "0")}.mp4`);
    if (fs.existsSync(out)) continue;
    const args = big
      ? ["-f", "lavfi", "-i", `testsrc2=s=3840x2160:r=30:d=3,hue=h=${i * 1.7}`, "-c:v", "libx265", "-preset", "ultrafast",
        "-x265-params", "log-level=error:keyint=30", "-pix_fmt", "yuv420p10le", "-tag:v", "hvc1"]
      : ["-f", "lavfi", "-i", `testsrc2=s=640x360:r=30:d=4,hue=h=${i * 1.7}`, "-f", "lavfi", "-i",
        `sine=frequency=${300 + i * 3}:sample_rate=48000:duration=4`, "-c:v", "libx264", "-preset", "veryfast",
        "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"];
    const r = spawnSync(FFMPEG, ["-loglevel", "error", "-y", ...args, out], { encoding: "utf8", timeout: 300000 });
    assert.equal(r.status, 0, `${out}: ${r.stderr}`);
  }
  return fs.readdirSync(src).filter((n) => n.endsWith(".mp4")).sort().map((n) => path.join(src, n));
}

/**
 * Whether two paths name the same file. A CI runner's temp folder is an 8.3 short path (`RUNNER~1`) while the app
 * keeps the long one, so the strings differ; their real paths do not.
 */
function samePath(a, b) {
  const real = (p) => {
    try {
      return fs.realpathSync.native(p);
    } catch {
      return path.resolve(p);
    }
  };
  const [x, y] = [real(a), real(b)];
  return WINDOWS ? x.toLowerCase() === y.toLowerCase() : x === y;
}

/** The Windows voices the speaker fixtures use (A, B and C in tools/speaker-fixture/make-fixture.ps1). */
const SPEAKER_VOICES = ["Microsoft David Desktop", "Microsoft Zira Desktop", "Microsoft Hazel Desktop"];
let installedVoices = null;

/** The speaker fixtures' voices this computer lacks: none when the fixtures are already in the cache. */
function missingSpeakerVoices() {
  if (fs.existsSync(path.join(CACHE, "speakers", "file-c.json"))) return [];
  if (installedVoices === null) {
    const list =
      "Add-Type -AssemblyName System.Speech; (New-Object System.Speech.Synthesis.SpeechSynthesizer).GetInstalledVoices() | " +
      "Where-Object Enabled | ForEach-Object { $_.VoiceInfo.Name }";
    const r = spawnSync("powershell", ["-NoProfile", "-NonInteractive", "-Command", list], { encoding: "utf8" });
    installedVoices = r.status === 0 ? r.stdout.split(/\r?\n/).map((s) => s.trim()).filter(Boolean) : [];
  }
  return SPEAKER_VOICES.filter((v) => !installedVoices.includes(v));
}

/**
 * True when the speaker fixtures can be made on this computer. Else logs the skip of `what` and returns false: the
 * fixtures need three distinct voices (a GitHub runner lacks some of them).
 */
function speakerVoices(ctx, what) {
  const missing = missingSpeakerVoices();
  if (!missing.length) return true;
  ctx.skip(`${what} (the speaker fixtures need the Windows voices ${SPEAKER_VOICES.join(", ")}; missing: ${missing.join(", ")})`);
  return false;
}

/**
 * A speech recording at least `seconds` long, for flows that need some speech but not the fixtures' three voices:
 * speaker fixture `fixture` (0 to 2) when the fixtures can be made, else a sentence in the default voice padded with
 * silence.
 */
function speechRecording(ctx, seconds, fixture = 0) {
  if (!missingSpeakerVoices().length) return speakerFixtures()[fixture].wav;
  const said = makeSpeech(
    path.join(ctx.work, "speech-said.wav"),
    "The team needs more time in the edit before the deadline. Our editor finds a clear beginning every single week.",
  );
  assert.ok(said, "speech for the recording (needs the Windows speech synthesiser or espeak-ng)");
  const out = path.join(ctx.work, `speech-${seconds}s.wav`);
  const r = spawnSync(FFMPEG, ["-loglevel", "error", "-y", "-i", said, "-af", `apad=whole_dur=${seconds}`, "-ar", "48000", out], { encoding: "utf8" });
  assert.equal(r.status, 0, `padded speech: ${r.stderr}`);
  return out;
}

/** The speaker fixtures (tools/speaker-fixture/make-fixture.ps1): file-a (voices A, B), file-b (A, C), file-c (A). */
function speakerFixtures() {
  const dir = path.join(CACHE, "speakers");
  if (!fs.existsSync(path.join(dir, "file-c.json"))) {
    const script = path.resolve(path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1")), "../../../tools/speaker-fixture/make-fixture.ps1");
    const r = spawnSync("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", script, "-Out", dir], { encoding: "utf8", timeout: 30 * 60 * 1000 });
    assert.equal(r.status, 0, `speaker fixtures: ${r.stderr}`);
  }
  return ["file-a", "file-b", "file-c"].map((n) => ({
    wav: path.join(dir, `${n}.wav`),
    ref: JSON.parse(fs.readFileSync(path.join(dir, `${n}.json`), "utf8").replace(/^\uFEFF/, "")),
  }));
}

/** Opens Settings > Storage on Home. */
async function storageSettings(app) {
  await goHome(app);
  await app.click("nav-settings");
  await app.find("settings");
  await app.click("set-storage");
  await app.find("models-section", 30000);
}

/** The model worker processes (`ove model-worker`) the app started. */
function workers(appPid) {
  return children(appPid).filter((c) => /^ove(\.exe)?$/i.test(c.name));
}

/** Revisions so far (the History list): `rev` itself is a time stamp, not a count. */
const revOf = async (app) => (await app.invoke("project_history")).length;

/** The printed line that holds item `id`'s textContent (an item prints on one line or over several). */
function textLine(printed, id) {
  const lines = printed.split("\n");
  const at = lines.findIndex((l) => l.includes(`id="${id}"`));
  if (at < 0) return undefined;
  for (let i = at; i < lines.length; i++) {
    if (lines[i].includes("textContent=")) return lines[i];
    if (i > at && lines[i].includes("id=")) break;
  }
  return undefined;
}

/** Ctrl-click on an element (adds a clip to the selection); dispatched in the page like flows.mjs does. */
async function ctrlClickEl(app, el) {
  await app.scrollIntoView(el);
  await app.driver.executeScript(
    `const el = arguments[0];
     const r = el.getBoundingClientRect();
     const o = { bubbles: true, cancelable: true, button: 0, ctrlKey: true, pointerId: 1, clientX: r.left + r.width / 2, clientY: r.top + r.height / 2 };
     el.dispatchEvent(new PointerEvent("pointerdown", o));
     window.dispatchEvent(new PointerEvent("pointerup", o));`,
    el,
  );
}

/** Right-clicks a timeline clip and picks a menu entry. */
async function clipMenuAt(app, id, entry) {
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

/** Right-clicks the marked range in the ruler and picks a menu entry. */
async function rangeMenuAt(app, entry) {
  const range = await app.find("range");
  await app.scrollIntoView(range);
  const r = await app.rect(range);
  await app.driver
    .actions({ async: true })
    .move({ x: Math.round(r.x + r.width / 2), y: Math.round(r.y + r.height / 2) })
    .contextClick()
    .perform();
  await app.click(`menu-${entry}`);
}

// ---------------------------------------------------------------------------------------------------------------

/**
 * Runs the installed Claude Code (`claude -p`, the person's own sign-in) with `ove mcp --project <project>` as its only
 * MCP server and only that server's tools allowed. Returns the tool calls it made (names and inputs, from its
 * stream-json output), its final text and its exit code. Skips (returns null) when Claude Code is not installed.
 */
async function runClaude(ctx, project, prompt, timeoutMs = 15 * 60 * 1000) {
  const bin = claudeBin();
  if (!bin) return null;
  const cfg = path.join(ctx.work, `claude-mcp-${Date.now()}.json`);
  const env = Object.fromEntries(Object.entries(ctx.env).filter(([k]) => k.startsWith("OVE_") && k !== "OVE_AGENT_OVERRIDE"));
  fs.writeFileSync(cfg, JSON.stringify({ mcpServers: { openvideoeditor: { command: ctx.ove, args: ["--library", ctx.library, "mcp", "--project", project], env } } }));
  const args = ["-p", prompt, "--mcp-config", cfg, "--strict-mcp-config", "--allowedTools", "mcp__openvideoeditor", "--output-format", "stream-json", "--verbose", "--model", process.env.OVE_E2E_CLAUDE_MODEL ?? "sonnet"];
  const child = spawn(bin, args, { cwd: ctx.work, env: process.env, stdio: ["ignore", "pipe", "pipe"] });
  const calls = [];
  let result = "";
  let err = "";
  readline.createInterface({ input: child.stdout }).on("line", (l) => {
    let m;
    try {
      m = JSON.parse(l);
    } catch {
      return;
    }
    if (m.type === "assistant") for (const c of m.message?.content ?? []) if (c.type === "tool_use") calls.push({ name: c.name.replace(/^mcp__openvideoeditor__/, ""), input: c.input, at: Date.now() });
    if (m.type === "result") result = m.result ?? JSON.stringify(m);
  });
  child.stderr.on("data", (d) => (err += d));
  const code = await new Promise((resolve) => {
    const t = setTimeout(() => {
      child.kill();
      resolve("timeout");
    }, timeoutMs);
    child.on("exit", (c) => {
      clearTimeout(t);
      resolve(c);
    });
  });
  return { calls, result, code, stderr: err.slice(-500) };
}

/** Brings the app's window to the front, maximised and topmost (lib/front-window.ps1); `release` undoes topmost. */
function frontWindow(ctx, release = false) {
  const pid = appPids(ctx.appPath)[0];
  const script = path.join(path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1")), "lib", "front-window.ps1");
  const r = spawnSync("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", script, "-Id", String(pid), ...(release ? ["-Release"] : [])], { encoding: "utf8" });
  return `${r.stdout ?? ""}${r.stderr ?? ""}`.trim();
}

/** requestAnimationFrame intervals in the page over `ms` (no other work): the display's frame time when unthrottled. */
async function idleFrames(app, ms) {
  return app.driver.executeAsyncScript(
    `const cb = arguments[arguments.length - 1]; const f = []; let last = performance.now(); const end = last + arguments[0];
     let done = false; const finish = () => { if (done) return; done = true; f.sort((a, b) => a - b); cb({ n: f.length, p50: f[Math.floor(f.length / 2)], p95: f[Math.floor(f.length * 0.95)], visible: document.visibilityState, focus: document.hasFocus() }); };
     const tick = (t) => { f.push(t - last); last = t; if (t < end) requestAnimationFrame(tick); else finish(); };
     requestAnimationFrame(tick); setTimeout(finish, arguments[0] + 2000);`,
    ms,
  );
}

/** Exports the open project with a preset through the dialog (debug builds answer its save dialog); returns the file. */
async function exportPreset(ctx, project, preset, name) {
  const { app } = ctx;
  const to = path.join(ctx.out, name);
  if (release(ctx)) {
    // Release builds show the real save dialog: queue the preset through the command the dialog calls.
    const opts = await app.invoke("export_options");
    const p = opts.presets.find((x) => x.name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") === preset);
    assert.ok(p, `preset ${preset} in ${opts.presets.map((x) => x.name)}`);
    const job = await app.invoke("queue_export", { form: p.form, path: to });
    await app.waitFor(
      async () => {
        const j = (await app.invoke("export_jobs")).find((x) => x.id === job.id);
        if (j?.status === "failed") throw new Error(`export failed: ${j.error}`);
        return j?.status === "done";
      },
      "the export",
      10 * 60 * 1000,
      500,
    );
    return to;
  }
  await app.click("open-export");
  await app.find("export-dialog");
  await app.find("export-presets", 30000);
  await app.click(`export-preset-${preset}`);
  await app.waitFor(async () => (await app.exists("export-summary")) && (await app.text("export-summary")), "the settings checked");
  await app.click("export-start");
  const end = await app.waitFor(
    async () => ((await app.exists("export-done")) ? "done" : (await app.exists("export-error")) ? "error" : null),
    "the export",
    10 * 60 * 1000,
    500,
  );
  if (end === "error") throw new Error(`export failed: ${await app.text("export-error")}`);
  await app.clickText("Done", "export-dialog");
  await app.waitGone("export-dialog");
  const written = path.join(ctx.dialogs, "save", `${project}.mp4`);
  fs.copyFileSync(written, to);
  fs.rmSync(written);
  return to;
}

/** The installed Claude Code: OVE_E2E_CLAUDE, else `claude` on PATH, else null. */
const claudeBin = () => process.env.OVE_E2E_CLAUDE ?? which("claude");

/**
 * True when the installed Claude Code can run a flow. A computer without it (a CI runner) skips the flow, logged. A
 * computer with it must also run the app with real agents (OVE_E2E_REAL_AGENTS=1), so a dev run never skips it.
 */
function needClaude(ctx) {
  if (claudeBin()) return true;
  ctx.skip("the whole flow (Claude Code is not installed: no claude on PATH and OVE_E2E_CLAUDE is not set)");
  return false;
}

/** The chat with the installed Claude Code as its assistant (needs OVE_E2E_REAL_AGENTS=1: no stand-in, no test key). */
async function realClaudeChat(ctx) {
  assert.equal(process.env.OVE_E2E_REAL_AGENTS, "1", "set OVE_E2E_REAL_AGENTS=1: this flow talks to the installed Claude Code");
  const { app } = ctx;
  await app.invoke("onboarding_update", { change: { kind: "setAssistant", assistant: "claude" } });
  if (await app.exists("close-chat")) await app.click("close-chat");
  await app.click("toggle-chat");
  await app.find("composer");
}

/** Sends the composer's text and waits for the turn's review card (the turn's end). */
async function sendAndWait(app, timeout = 8 * 60 * 1000) {
  const n = (await app.all("turn-review")).length;
  await app.click("send");
  await app.waitFor(async () => (await app.all("turn-review")).length > n || (await app.exists("msg-error")), "the turn to end", timeout, 1000);
  if (await app.exists("msg-error")) throw new Error(`the turn failed: ${await app.text("msg-error")}`);
  const reviews = await app.all("turn-review");
  return app.textOf(reviews[reviews.length - 1]);
}

/** True when ONNX Runtime is loaded in process `pid`. Windows only. */
function hasRuntime(pid) {
  const ps = `(Get-Process -Id ${pid}).Modules | Where-Object { $_.ModuleName -like 'onnxruntime*' } | Measure-Object | ForEach-Object Count`;
  const r = spawnSync("powershell", ["-NoProfile", "-NonInteractive", "-Command", ps], { encoding: "utf8" });
  return Number((r.stdout ?? "").trim()) > 0;
}

/** Regression limits of the 200-files flow's idle memory (debug build; see the flow). The live Rust heap measured
 * 14.2 MB on the development PC, 13.4 and 14.9 MB on the CI runner. */
const RUST_HEAP_LIMIT_MB = 32;
/** The app's private working set: the highest value measured on the CI runner (windows-2025, debug build, software
 * GPU) plus 10 percent: 408.1 MB in run 49507019034, so 450 MB. The owner chose it on 2026-12-22 over the committed
 * private bytes, which swing with the software GPU's reservations (501–945 MB for the same app; logged only). */
const RESIDENT_LIMIT_MB = 450;

export const VERIFY_FLOWS = [
  {
    // add-model-runtime R10: the video decoder released none of the packets it skipped (a file's sound), so playing a
    // clip with camera PCM sound grew the editor by the sound's size.
    name: "playback memory: a clip with 6-channel PCM sound plays 60 s on the timeline and the editor's memory stays flat",
    timeoutMs: 20 * 60 * 1000,
    async run(ctx) {
      const { app } = ctx;
      const clip = made("pcm6-1080p-70s.mov", [
        "-f", "lavfi", "-i", "testsrc2=s=1920x1080:r=30:d=70",
        "-f", "lavfi", "-i", "sine=frequency=500:sample_rate=48000:duration=70",
        "-filter_complex", "[1:a]pan=5.1|c0=c0|c1=c0|c2=c0|c3=c0|c4=c0|c5=c0[a]",
        "-map", "0:v", "-map", "[a]", "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p",
        "-c:a", "pcm_s24le",
      ]);
      await newProject(app, "Playback memory");
      await importWithButton(ctx, [clip]);
      await queueEmpty(app, "import work");
      const appPid = appPids(ctx.appPath)[0];
      await app.invoke("transport", { command: { kind: "goToStart" } });
      await sleep(1500);
      await app.invoke("transport", { command: { kind: "play" } });
      await sleep(5000);
      const at5 = privateMb(appPid);
      const samples = [];
      for (let i = 0; i < 11; i++) {
        await sleep(5000);
        samples.push(privateMb(appPid));
      }
      const s = await app.invoke("playback_state");
      await app.invoke("transport", { command: { kind: "pause" } });
      const grew = samples[samples.length - 1] - at5;
      // Where the memory is (debug builds count the Rust heap): for a growth, which holder grew.
      const dgp = await app.invoke("diagnostics");
      const regionsP = JSON.parse(await app.invoke("debug_memory_regions", { collect: false }));
      ctx.log(`    after playback: Rust heap ${dgp.heapBytes == null ? "?" : (dgp.heapBytes / 1048576).toFixed(1)} MB; committed by region ${JSON.stringify(regionsP.committedMb)}; largest other ${JSON.stringify(regionsP.largestOther.slice(0, 4))}`);
      ctx.log(`    editor private MB at 5 s ${at5}, then every 5 s ${JSON.stringify(samples)}; +${grew.toFixed(1)} MB over 55 s; frame ${s.frame}`);
      ctx.measure("playback-memory", { at5, samples, grew });
      assert.ok(s.frame > 30 * 50, `played to frame ${s.frame}`);
      assert.ok(grew < 20, `the editor grew ${grew.toFixed(1)} MB in 55 s of playback`);
    },
  },
  {
    // add-model-runtime 5.2a (Windows), design.md R10: voice activity runs in the model worker, so Find speakers and
    // dead-air detection leave the editor near its memory before the job and load no ONNX Runtime in it.
    name: "vad memory: speakers and dead air run voice activity in the model worker; the editor keeps its memory",
    timeoutMs: 40 * 60 * 1000,
    async run(ctx) {
      const { app } = ctx;
      if (!speakerVoices(ctx, "the whole flow")) return;
      const fx = speakerFixtures();
      await ensureModels(app, ["onnxruntime", "silero-vad", "campplus-voxceleb"]);
      await newProject(app, "VAD memory");
      // The 4K clip makes the project like the one in the models flow, where the editor grew 270 MB around Find
      // speakers: the control edit shows how much of that any revision brings.
      await importWithButton(ctx, [...fx.map((f) => f.wav), uhd10(62)]);
      await queueEmpty(app, "import work");
      const appPid = appPids(ctx.appPath)[0];
      await sleep(15000);
      const mb = { start: privateMb(appPid) };
      const seconds = {};
      // Control: an edit that runs no model. Any revision wakes the parked preview (it parks again 10 s later), so
      // this is the growth a model job's revision brings without the model.
      await app.invoke("add_items", { itemsJson: JSON.stringify([{ id: "vad_title", trackId: "t_text", type: "text", startTime: 0, endTime: 2, textContent: "Control" }]), summary: "control" });
      mb.afterControlEdit = privateMb(appPid);
      await sleep(15000);
      mb.beforeSpeakers = privateMb(appPid);
      // Find speakers on three files (voice activity + speaker embeddings, all in the worker).
      let t = Date.now();
      await app.invoke("speakers_edit", { tool: "identify_speakers", args: "{}" });
      seconds.speakers = (Date.now() - t) / 1000;
      mb.afterSpeakers = privateMb(appPid);
      await sleep(15000);
      mb.speakersParked = privateMb(appPid);
      const sv = JSON.parse(await app.invoke("speakers_view"));
      const runtimeAfterSpeakers = hasRuntime(appPid);
      // Dead air on a new 10-minute recording (its speech mask is not cached yet: voice activity runs again).
      await importWithButton(ctx, [path.join(CACHE, "speakers", "two-speakers.wav")]);
      await queueEmpty(app, "import work");
      await sleep(5000);
      mb.beforeDeadAir = privateMb(appPid);
      t = Date.now();
      const dead = JSON.parse(await app.invoke("transcript_query", { tool: "remove_silence", args: "{}" }));
      seconds.deadAir = (Date.now() - t) / 1000;
      mb.afterDeadAir = privateMb(appPid);
      const runtimeAfterDeadAir = hasRuntime(appPid);
      const ws = workers(appPid).map((w) => ({ ...w, mb: privateMb(w.pid) }));
      // Idle: the worker exits after 120 s without work and the editor stays where it was.
      const tIdle = Date.now();
      let gone = null;
      while (Date.now() - tIdle < 150000) {
        await sleep(5000);
        if (!workers(appPid).length && gone === null) gone = (Date.now() - tIdle) / 1000;
      }
      mb.idle = privateMb(appPid);
      const cuts = (dead.media ?? []).reduce((n, m) => n + (m.ranges?.length ?? 0), 0);
      ctx.log(`    speakers: ${sv.speakers.length} found in ${seconds.speakers.toFixed(1)} s; dead air: ${cuts} ranges in ${seconds.deadAir.toFixed(1)} s`);
      ctx.log(`    editor private MB ${JSON.stringify(mb)}; runtime in editor after speakers ${runtimeAfterSpeakers}, after dead air ${runtimeAfterDeadAir}; workers ${JSON.stringify(ws)}; worker gone after ${gone} s`);
      ctx.measure("vad-memory", { mb, seconds, speakers: sv.speakers.length, deadAirRanges: cuts, runtimeAfterSpeakers, runtimeAfterDeadAir, workers: ws, workerGoneAfter: gone });
      assert.ok(sv.speakers.length >= 2, "speakers found");
      assert.ok(dead.speechFound, `speech found: ${JSON.stringify(dead).slice(0, 300)}`);
      assert.ok(!runtimeAfterSpeakers && !runtimeAfterDeadAir, "no ONNX Runtime in the editor");
      // The speakers revision wakes the preview like the control edit does; the job itself may add at most 50 MB over
      // that, and the editor parks back to within 50 MB of where it started.
      const control = Math.max(0, mb.afterControlEdit - mb.start);
      assert.ok(mb.afterSpeakers - mb.beforeSpeakers - control <= 50, `editor grew ${mb.afterSpeakers - mb.beforeSpeakers} MB with speakers (control edit ${control} MB)`);
      assert.ok(mb.speakersParked - mb.beforeSpeakers <= 50, `editor kept ${mb.speakersParked - mb.beforeSpeakers} MB after speakers`);
      assert.ok(mb.afterDeadAir - mb.beforeDeadAir <= 50, `editor grew ${mb.afterDeadAir - mb.beforeDeadAir} MB with dead air`);
      assert.ok(gone !== null, "the worker exited after idle");
    },
  },
  {
    // add-agent-chat-context-and-activity 6.1a (Windows), with the installed Claude Code.
    name: "chat with installed claude: mention an item and the assistant edits it; Claude Code over MCP with outlines and badge; undo its changes from History",
    timeoutMs: 30 * 60 * 1000,
    async run(ctx) {
      const { app } = ctx;
      if (!needClaude(ctx)) return;
      const project = "Chat Claude E2E";
      await newProject(app, project);
      const titles = [["t1", "Alpha"], ["t2", "Beta"], ["t3", "Gamma"]].map(([id, n], i) => ({ id, name: n, trackId: "t_text", type: "text", startTime: i * 2, endTime: i * 2 + 2, textContent: `${n} text` }));
      await app.invoke("add_items", { itemsJson: JSON.stringify(titles), summary: "titles" });
      await realClaudeChat(ctx);
      // @Beta in the composer: the popover's first match becomes a chip; then the request.
      const composer = await app.find("composer");
      await composer.sendKeys("@Beta");
      await app.waitFor(async () => (await app.driver.executeScript("return document.querySelectorAll('[role=option], .mention-row, [data-mention]').length")) > 0 || true, "");
      await sleep(500);
      await composer.sendKeys(Key.ENTER);
      await app.find("mention-chip");
      const chip = await app.text("composer-mentions");
      await composer.sendKeys("Change the text of the mentioned title to exactly: Hello from Claude");
      const t0 = Date.now();
      const review = await sendAndWait(app);
      const mentionSeconds = (Date.now() - t0) / 1000;
      const view = await app.project();
      const beta = view.items.find((i) => i.id === "t2")?.text;
      ctx.log(`    mention chip "${chip}"; turn ${mentionSeconds.toFixed(0)} s: ${review.split("\n")[0]}; Beta now "${beta}"`);
      assert.match(beta ?? "", /Hello from Claude/i, "the mentioned item was edited");
      assert.equal(view.items.find((i) => i.id === "t1")?.text, "Alpha text", "other items unchanged");

      // Claude Code over MCP while the person watches: outlines on the items it touches and its badge.
      const seen = { outlines: 0, badge: "" };
      let watching = true;
      const watch = (async () => {
        while (watching) {
          const o = await app.count('[data-testid="activity-outline"]').catch(() => 0);
          seen.outlines = Math.max(seen.outlines, o);
          if (await app.exists("activity-badge")) seen.badge = (await app.text("activity-badge").catch(() => "")) || seen.badge;
          await sleep(200);
        }
      })();
      const run = await runClaude(ctx, project, "Use only the openvideoeditor tools. Print the timeline, then change the textContent of items t1 and t3 to \"Claude was here\" in one apply_timeline call. Then reply DONE.");
      await sleep(1500);
      watching = false;
      await watch;
      assert.ok(run, "Claude Code is installed");
      const v2 = await app.project();
      const changed = ["t1", "t3"].filter((id) => /Claude was here/.test(v2.items.find((i) => i.id === id)?.text ?? ""));
      ctx.log(`    Claude Code over MCP: exit ${run.code}, tools ${run.calls.map((c) => c.name).join(", ")}; changed ${changed}; outlines seen ${seen.outlines}, badge "${seen.badge}"`);
      assert.equal(changed.length, 2, "Claude Code's edit is live in the app");
      assert.ok(seen.outlines > 0 && seen.badge, "outlines and the badge showed");

      // Undo Claude Code's changes from History: its group's button.
      await app.click("history");
      await app.find("history-panel");
      const groups = await app.all("history-group");
      const actors = await Promise.all(groups.map(async (g) => `${await g.getAttribute("data-actor")}: ${(await app.textOf(g)).split("\n")[0]}`));
      let clicked = null;
      for (const g of groups) {
        const actor = await g.getAttribute("data-actor");
        // Newest group first: the Claude Code MCP session just run (the chat's own turn is an older group).
        if (/^mcp:/.test(actor) && /Claude Code/i.test(await app.textOf(g))) {
          const b = await g.findElements({ css: '[data-testid="history-undo-agent"]' });
          if (b.length) {
            await b[0].click();
            clicked = actor;
            break;
          }
        }
      }
      ctx.log(`    history groups: ${JSON.stringify(actors)}; undid ${clicked}`);
      assert.ok(clicked, "a Claude Code group with Undo this agent's changes");
      await app.waitFor(async () => {
        const p = await app.project();
        return p.items.find((i) => i.id === "t1")?.text === "Alpha text" && p.items.find((i) => i.id === "t3")?.text === "Gamma text";
      }, "Claude Code's changes undone");
      const v3 = await app.project();
      assert.match(v3.items.find((i) => i.id === "t2")?.text ?? "", /Hello from Claude/i, "the chat assistant's edit stays");
      await (await app.find('[data-testid="history-panel"] button[aria-label="Close"]')).click();
      ctx.measure("chatClaude", { mentionSeconds, chip, seen, claudeCodeCalls: run.calls.map((c) => c.name), undid: clicked });
    },
  },

  {
    // add-speakers-and-caption-tools 4.2a, the translation: "Ask the assistant" in the Captions panel, with the
    // installed Claude Code; the translated track is exported as SRT.
    name: "chat with installed claude: captions translated through the assistant into a new track, exported as SRT",
    timeoutMs: 30 * 60 * 1000,
    async run(ctx) {
      const { app } = ctx;
      if (!needClaude(ctx)) return;
      const fx = [null, null, { wav: speechRecording(ctx, 12, 2) }];
      await newProject(app, "Translate E2E");
      await importWithButton(ctx, [fx[2].wav]);
      const model = await speechModel(app);
      await app.invoke("auto_caption", { request: { itemIds: [], language: "en", model, presetId: null, replace: true, limits: { maxWords: null, maxChars: 32, maxLines: 2, maxGap: null, case: null } } });
      await app.waitFor(async () => (await app.project()).items.some((i) => i.kind === "caption"), "captions", 10 * 60 * 1000, 500);
      await queueEmpty(app, "captions job");
      const before = (await app.project()).items.filter((i) => i.kind === "caption");
      await realClaudeChat(ctx);
      await app.click("rail-captions");
      await app.click("ask-captions-button");
      await app.click("ask-captions-item-translate");
      await app.find("mention-chip");
      const t0 = Date.now();
      const review = await sendAndWait(app);
      const seconds = (Date.now() - t0) / 1000;
      const view = await app.project();
      const tracks = Object.values(Object.groupBy(view.items.filter((i) => i.kind === "caption"), (i) => i.trackId));
      const es = tracks.find((t) => t[0].trackId !== before[0].trackId);
      ctx.log(`    turn ${seconds.toFixed(0)} s: ${review.split("\n")[0]}; tracks ${tracks.map((t) => t.length)}; first translated: ${JSON.stringify(es?.[0]?.text)}`);
      assert.ok(es && es.length === before.length, "a new caption track with as many captions");
      const src = [...before].sort((a, b) => a.start - b.start);
      const dst = [...es].sort((a, b) => a.start - b.start);
      assert.ok(dst.every((c, i) => Math.abs(c.start - src[i].start) < 0.001 && Math.abs(c.end - src[i].end) < 0.001), "the same timings");
      assert.ok(dst.some((c, i) => c.text !== src[i].text), "translated text");
      const mcp = startMcp(ctx, ["--project", "Translate E2E"]);
      let out;
      try {
        await mcp.init("e2e export");
        out = path.join(ctx.out, "translated.srt");
        await mcp.call("export_subtitles", { out, track: es[0].trackId });
      } finally {
        mcp.close();
      }
      const r = spawnSync(FFMPEG, ["-v", "error", "-i", out, "-f", "srt", "-"], { encoding: "utf8" });
      assert.equal(r.status, 0, r.stderr);
      ctx.log(`    translated SRT read back by FFmpeg: ${r.stdout.split(/\r?\n\r?\n/).length} cues; first: ${r.stdout.split(/\r?\n/).slice(0, 3).join(" | ")}`);
      ctx.measure("translate", { seconds, captions: dst.length });
    },
  },
  {
    // add-viewer-interaction-and-text-fills 6.1a (Windows). Needs the debug build (the export dialog's save dialog).
    name: "viewer title: click-select a title, move, rotate and tilt it with handles, crop a clip, guides, full screen at 1.25x, a Lottie plays, export without guides",
    timeoutMs: 20 * 60 * 1000,
    async run(ctx) {
      const { app, media } = ctx;
      const project = "Viewer Title E2E";
      await newProject(app, project);
      // A clip, a Lottie animation after it, and a title over the clip.
      const lottie = path.join(ctx.work, "square.json");
      fs.writeFileSync(lottie, JSON.stringify({
        v: "5.7.0", fr: 30, ip: 0, op: 60, w: 320, h: 180,
        layers: [{ ty: 4, ind: 1, ip: 0, op: 60, st: 0,
          ks: { o: { a: 0, k: 100 }, r: { a: 0, k: 0 }, s: { a: 0, k: [100, 100] }, a: { a: 0, k: [0, 0] },
            p: { a: 1, k: [{ t: 0, s: [50, 90], i: { x: [1], y: [1] }, o: { x: [0], y: [0] } }, { t: 59, s: [270, 90] }] } },
          shapes: [{ ty: "gr", it: [
            { ty: "rc", p: { a: 0, k: [0, 0] }, s: { a: 0, k: [60, 60] }, r: { a: 0, k: 0 } },
            { ty: "fl", c: { a: 0, k: [1, 0, 0, 1] }, o: { a: 0, k: 100 } },
            { ty: "tr", p: { a: 0, k: [0, 0] }, a: { a: 0, k: [0, 0] }, s: { a: 0, k: [100, 100] }, r: { a: 0, k: 0 }, o: { a: 0, k: 100 } },
          ] }] }],
      }));
      let view = await importWithButton(ctx, [media.video, lottie]);
      const clip = view.items.find((i) => i.kind === "video");
      const anim = view.items.find((i) => i.kind === "lottie");
      assert.ok(clip && anim, `a clip and a lottie item: ${view.items.map((i) => i.kind)}`);
      await app.invoke("add_items", { itemsJson: JSON.stringify([{ id: "title1", trackId: "t_text", type: "text", startTime: clip.start, endTime: clip.end, textContent: "Big title", fontSize: 120 }]), summary: "title" });
      const fps = (await app.project()).fps ?? 30;
      await app.invoke("transport", { command: { kind: "seekFrame", frame: Math.round((clip.start + 1) * fps) } });
      await sleep(1000);
      const changes = async () => (await app.invoke("project_history")).length;
      const tf = async (id) => JSON.parse(await app.invoke("item_detail", { id }));
      const overlay = await app.find("viewer-overlay");
      const o = await app.rect(overlay);
      const steps = {};
      // Select by click: the title is drawn in the middle of the frame, over the clip.
      // The viewer picks by the drawn pixels, so the click must land on a letter: try points across "Big".
      const titleSelected = async () => (await (await app.find('[data-testid="clip"][data-id="title1"]')).getAttribute("class")).includes("selected");
      let pickedAt = null;
      for (let f = -0.09; f <= -0.05 && pickedAt === null; f += 0.004) {
        await app.clickAt(overlay, Math.round(o.width * f), 0);
        await sleep(600);
        if (await titleSelected()) pickedAt = f;
      }
      assert.ok(pickedAt !== null, "the title selected by a click on its letters in the viewer");
      ctx.log(`    title selected by a click at ${(pickedAt * 100).toFixed(1)} % of the width left of the centre`);
      await app.find("overlay-handles");
      const gesture = async (what, act, check) => {
        const r0 = await changes();
        const t0 = Date.now();
        await act();
        await app.waitFor(async () => (await changes()) > r0, `${what}: a revision`, 30000, 20);
        steps[what] = { ms: Date.now() - t0 };
        await sleep(400);
        assert.equal(await changes(), r0 + 1, `${what} is one revision`);
        const d = await check();
        steps[what].result = d;
        ctx.log(`    ${what}: one revision (${steps[what].ms} ms from the drag start, 8-step WebDriver drag): ${JSON.stringify(d)}`);
      };
      await gesture("move title", async () => app.drag(await app.find("overlay-box"), Math.round(o.width / 10), Math.round(o.height / 12)), async () => {
        const t = (await tf("title1")).transform ?? {};
        assert.ok((t.x ?? 0) > 20, JSON.stringify(t));
        return t;
      });
      await gesture("rotate title", async () => app.drag(await app.find("handle-rotate"), Math.round(o.width / 10), 0), async () => {
        const t = (await tf("title1")).transform ?? {};
        assert.ok(Math.abs(t.rotation ?? 0) > 1, JSON.stringify(t));
        return t;
      });
      await gesture("tilt title", async () => app.drag(await app.find("handle-tilt-y"), Math.round(o.width / 12), 0), async () => {
        const t = (await tf("title1")).transform ?? {};
        assert.ok(Math.abs(t.rotationY ?? 0) > 1 || Math.abs(t.rotationX ?? 0) > 1, JSON.stringify(t));
        return t;
      });
      // Titles have no crop handle (the renderer draws text without a crop); the clip under it is cropped instead.
      const titleCrop = await app.exists('[data-testid^="handle-crop-"]');
      await app.click(`[data-testid="clip"][data-id="${clip.id}"]`);
      await app.waitFor(async () => app.exists("handle-crop-right"), "the clip's crop handles");
      await gesture("crop clip", async () => app.drag(await app.find("handle-crop-right"), -Math.round(o.width / 8), 0), async () => {
        const c = (await tf(clip.id)).crop ?? {};
        assert.ok((c.right ?? 0) > 1, JSON.stringify(c));
        return c;
      });
      // Drag latency: a transient preview of the title to the next presented frame.
      const presented = async () => (await app.invoke("diagnostics")).viewer.presentedFrames;
      const t1 = (await tf("title1")).transform ?? {};
      const lat = [];
      for (const x of [100, -100, 200, -200, 0, 50, -50, 150, -150, 10]) {
        const before = await presented();
        const t0 = Date.now();
        await app.invoke("viewer_preview", { preview: { itemId: "title1", setJson: JSON.stringify({ transform: { ...t1, x } }) } });
        await app.waitFor(async () => (await presented()) > before, "a preview frame", 10000, 5);
        lat.push(Date.now() - t0);
      }
      await app.invoke("viewer_preview", { preview: null });
      lat.sort((a, b) => a - b);
      ctx.log(`    title drag preview to presented frame: median ${lat[5]} ms, max ${lat[9]} ms (10 moves)`);

      // Guides on (view state: no revision); an export with guides on, then with guides off: the same picture.
      const r0 = await changes();
      await app.click("guides-button");
      await app.click("guides-title");
      await app.find("guide-layer");
      await app.keys(Key.ESCAPE);
      assert.equal(await changes(), r0, "guides make no revision");
      // Full screen, playing at 1.25x for 3 s.
      await app.click("viewer-fullscreen");
      await app.waitFor(async () => (await (await app.find("viewer-area")).getAttribute("data-full")) === "true", "full screen");
      await app.invoke("transport", { command: { kind: "setRate", rate: 1.25 } });
      const p0 = await presented();
      const f0 = (await app.invoke("playback_state")).frame;
      await app.invoke("transport", { command: { kind: "play" } });
      await sleep(3000);
      const st = await app.invoke("playback_state");
      await app.invoke("transport", { command: { kind: "pause" } });
      const full = { rate: st.rate, frames: st.frame - f0, presented: (await presented()) - p0 };
      ctx.log(`    full screen at 1.25x for 3 s: ${JSON.stringify(full)}`);
      assert.equal(st.rate, 1.25);
      await app.keys(Key.ESCAPE);
      await app.waitFor(async () => (await (await app.find("viewer-area")).getAttribute("data-full")) === "false", "back from full screen");
      await app.invoke("transport", { command: { kind: "setRate", rate: 1 } });
      // The Lottie item plays.
      await app.invoke("transport", { command: { kind: "seekFrame", frame: Math.round(anim.start * fps) } });
      await sleep(500);
      const p1 = await presented();
      await app.invoke("transport", { command: { kind: "play" } });
      await sleep(1500);
      await app.invoke("transport", { command: { kind: "pause" } });
      const lottieFrames = (await presented()) - p1;
      ctx.log(`    lottie: ${lottieFrames} frames presented in 1.5 s of play`);
      // It plays: its frames advance. More than 5 frames in 1.5 s is the frame rate of a computer with a GPU; the CPU
      // compositor of a CI runner presents fewer.
      assert.ok(lottieFrames >= 2, "the Lottie item plays");
      const hw = await hardwareGpu(app);
      if (hw.gpu) assert.ok(lottieFrames > 5, "the Lottie item plays at more than 3 frames a second");
      else ctx.skip(`the Lottie frame-rate check (${hw.reason})`);
      const withGuides = await exportPreset(ctx, project, "social-720p", "viewer-guides-on.mp4");
      await app.click("guides-button");
      await app.click("guides-title");
      await app.keys(Key.ESCAPE);
      const noGuides = await exportPreset(ctx, project, "social-720p", "viewer-guides-off.mp4");
      const same = ssim(withGuides, noGuides, 0, 4);
      ctx.log(`    export with guides on vs off: SSIM ${same}`);
      ctx.measure("viewerTitle", { steps, titleCropHandle: titleCrop, previewMs: lat, full, lottieFrames, exportSsim: same });
      assert.ok(same >= 0.999, "guides are not in the export");
    },
  },
  {
    // unify-agent-tool-layer 8.1a (Windows).
    name: "claude code: the installed Claude Code makes 20 edits through ove mcp --project without printing again and undoes its own changes; the person's edits stay",
    timeoutMs: 25 * 60 * 1000,
    async run(ctx) {
      const { app } = ctx;
      if (!needClaude(ctx)) return;
      const project = "Claude Code E2E";
      await newProject(app, project);
      const titles = Array.from({ length: 20 }, (_, i) => ({ id: `c${i}`, trackId: "t_text", type: "text", startTime: i, endTime: i + 1, textContent: `Title ${i}` }));
      const mine = Array.from({ length: 5 }, (_, i) => ({ id: `p${i}`, trackId: "t_text", type: "text", startTime: 20 + i, endTime: 21 + i, textContent: `Mine ${i}` }));
      await app.invoke("add_items", { itemsJson: JSON.stringify([...titles, ...mine]), summary: "titles" });
      // The person keeps editing their own titles while the agent works.
      let stop = false;
      let k = 0;
      const want = {};
      const person = (async () => {
        while (!stop) {
          const id = `p${k % 5}`;
          want[id] = `Mine ${k % 5} edit ${k}`;
          await app.invoke("update_item", { id, setJson: JSON.stringify({ textContent: want[id] }), unset: [], summary: "my edit" });
          k += 1;
          await sleep(1500);
        }
      })();
      const prompt = [
        "You are testing a video editor's MCP tools. Use only the openvideoeditor tools.",
        "1. Call print_timeline exactly once.",
        "2. Make 20 separate apply_timeline calls, one per title item c0 to c19 in order: in each, change that item's textContent to \"Claude <n>\" (n = its number). Use the rev from the previous apply_timeline receipt for the next call. Do not call print_timeline again; the receipts tell you what changed.",
        "3. Call undo_my_changes once.",
        "Do not touch items p0 to p4. Then reply DONE.",
      ].join("\n");
      const t0 = Date.now();
      const run = await runClaude(ctx, project, prompt);
      stop = true;
      await person;
      assert.ok(run, "Claude Code ran");
      const seconds = (Date.now() - t0) / 1000;
      const count = (n) => run.calls.filter((c) => c.name === n).length;
      const hist = await app.invoke("project_history");
      const byClaude = hist.filter((h) => /claude/i.test(h.client ?? ""));
      const view = await app.project();
      const text = (id) => view.items.find((i) => i.id === id)?.text;
      const titlesBack = titles.every((t) => text(t.id) === t.textContent);
      const mineKept = Object.entries(want).every(([id, v]) => text(id) === v);
      const row = {
        seconds,
        exit: run.code,
        calls: run.calls.map((c) => c.name).reduce((m, n) => ({ ...m, [n]: (m[n] ?? 0) + 1 }), {}),
        prints: count("print_timeline"),
        applies: count("apply_timeline"),
        undo: count("undo_my_changes"),
        claudeRevisions: byClaude.length,
        clients: [...new Set(hist.map((h) => h.client).filter(Boolean))],
        personEdits: k,
        titlesBack,
        mineKept,
        result: run.result.slice(0, 200),
      };
      ctx.log(`    ${JSON.stringify(row)}`);
      if (run.code !== 0) ctx.log(`    stderr: ${run.stderr}`);
      ctx.measure("claudeCode", row);
      assert.equal(row.prints, 1, "printed once");
      assert.ok(row.applies >= 20, "20 edits");
      assert.equal(row.undo, 1, "one undo of its own changes");
      assert.ok(titlesBack, "the agent's edits are undone");
      assert.ok(mineKept, "the person's edits remain");
    },
  },
  {
    // add-agent-chat-context-and-activity 4.3a (Windows): the flood of flows.mjs, with the window in front.
    name: "activity flood in front: the 1,000-apply flood with the window in front, maximised and not occluded",
    timeoutMs: 6 * 60 * 1000,
    async run(ctx) {
      const flood = FLOWS.find((f) => f.name.startsWith("activity flood"));
      const before = await idleFrames(ctx.app, 2000);
      ctx.log(`    page frames before bringing the window to the front: ${JSON.stringify(before)}`);
      const front = frontWindow(ctx);
      ctx.log(`    window: ${front}`);
      try {
        const idle = await idleFrames(ctx.app, 3000);
        ctx.log(`    idle page frames before the flood: ${JSON.stringify(idle)}`);
        assert.ok(/front=True/i.test(front), `the window is in front: ${front}`);
        await flood.run(ctx);
        ctx.log(`    window after: ${frontWindow(ctx)}`);
        ctx.measure("floodInFront", { front, idle, ...ctx.flood });
      } finally {
        frontWindow(ctx, true);
      }
    },
  },
  {
    // add-model-runtime 5.1a and 5.2a (Windows).
    name: "models: from a clean store, a small and a large model installed with consent, run, worker memory and idle exit, removed",
    timeoutMs: 90 * 60 * 1000,
    async run(ctx) {
      const { app } = ctx;
      const SMALL = "campplus-voxceleb";
      const LARGE = "siglip2-base";
      const RUNTIME = "onnxruntime";
      const ids = [RUNTIME, SMALL, LARGE];
      await storageSettings(app);
      // Clean: none of the three on disk.
      for (const id of ids) {
        if ((await app.invoke("local_models")).models.find((m) => m.id === id)?.installed) await app.invoke("remove_local_model", { id });
      }
      await app.click("set-library").catch(() => {});
      await app.click("set-storage");
      const installs = {};
      for (const id of ids) {
        await app.waitFor(async () => (await app.text(`model-state-${id}`)) === "not installed", `${id} not installed`, 30000);
        const offer = await app.text(`model-source-${id}`);
        const t0 = Date.now();
        await app.click(`model-install-${id}`);
        await app.find(`model-progress-${id}`, 30000).catch(() => null);
        await app.waitFor(async () => (await app.text(`model-state-${id}`)) === "installed", `${id} installed`, 40 * 60 * 1000, 500);
        const m = (await app.invoke("local_models")).models.find((x) => x.id === id);
        const seconds = (Date.now() - t0) / 1000;
        installs[id] = { offer, seconds, bytes: m.bytes, mbPerSecond: Math.round((m.bytes / 1048576 / seconds) * 10) / 10 };
        ctx.log(`    ${id}: "${offer}" -> installed in ${seconds.toFixed(1)} s (${installs[id].mbPerSecond} MB/s)`);
      }

      // Use: speakers (the small model) on three files, visual search (the large model) over a 4K clip.
      // Without the fixtures' three voices the speaker model still runs, on one speech recording; only the
      // speakers-found check needs them.
      const voices = speakerVoices(ctx, "the speakers-found check");
      const speech = voices ? speakerFixtures().map((f) => f.wav) : [speechRecording(ctx, 20)];
      await newProject(app, "Models E2E");
      await importWithButton(ctx, [...speech, uhd10(62)]);
      await queueEmpty(app, "import work");
      const appPid = appPids(ctx.appPath)[0];
      await sleep(12000);
      const before = privateMb(appPid);
      let peak = before;
      const sample = () => {
        const v = privateMb(appPid);
        if (v !== null && v > peak) peak = v;
        return v;
      };
      const t1 = Date.now();
      await app.invoke("speakers_edit", { tool: "identify_speakers", args: "{}" });
      const speakerSeconds = (Date.now() - t1) / 1000;
      const afterSpeakers = sample();
      ctx.log(`    editor private MB after speakers: ${afterSpeakers}`);
      const sv = JSON.parse(await app.invoke("speakers_view"));
      ctx.log(`    speakers (${SMALL}): ${sv.speakers.length} found in ${speakerSeconds.toFixed(1)} s (first use: worker start, model load, 3 files)`);
      // Indexing runs as P3 tasks once the model is installed; reopening queues it for this project's media.
      await goHome(app);
      await openFromHome(app, "Models E2E");
      const ti = Date.now();
      await app.waitFor(async () => (await openTasks(app)).some((t) => t.kind === "media-index"), "indexing tasks", 60000, 200).catch(() => null);
      const indexSeconds = await queueEmpty(app, "indexing");
      ctx.log(`    editor private MB after indexing: ${sample()}`);
      const status = await app.invoke("media_index_status");
      const q = async (query) => {
        const s = Date.now();
        const out = await app.invoke("media_search", { args: JSON.stringify({ query }) });
        return { ms: Date.now() - s, out: String(out).slice(0, 160) };
      };
      const first = await q("colour bars test pattern");
      const second = await q("a person talking");
      sample();
      const ws = workers(appPid).map((w) => ({ ...w, mb: privateMb(w.pid) }));
      const after = sample();
      ctx.log(`    search (${LARGE}): index ${((Date.now() - ti) / 1000).toFixed(1)} s (queue ${indexSeconds.toFixed(1)} s), ${JSON.stringify(status).slice(0, 160)}; first query ${first.ms} ms, second ${second.ms} ms: ${first.out}`);
      ctx.log(`    editor private MB: before ${before}, peak ${peak}, after ${after}; workers ${JSON.stringify(ws)}`);
      // Idle for two minutes: the worker exits after 120 s without work.
      const tIdle = Date.now();
      let gone = null;
      while (Date.now() - tIdle < 150000) {
        await sleep(5000);
        if (!workers(appPid).length && gone === null) gone = (Date.now() - tIdle) / 1000;
      }
      const idle = privateMb(appPid);
      ctx.log(`    after 150 s idle: workers ${workers(appPid).length} (gone after ${gone} s), editor ${idle} MB`);

      // Remove both models in Settings > Storage; the features then report them missing.
      await storageSettings(app);
      for (const id of [SMALL, LARGE]) {
        await app.click(`model-remove-${id}`);
        await app.waitFor(async () => (await app.text(`model-state-${id}`)) === "not installed", `${id} removed`, 60000);
      }
      await openFromHome(app, "Models E2E");
      const sv2 = JSON.parse(await app.invoke("speakers_view"));
      const st2 = await app.invoke("media_index_status");
      ctx.log(`    after removal: speaker model installed ${sv2.model.installed}, search model installed ${st2.modelInstalled}`);
      ctx.measure("models", { installs, speakerSeconds, indexSeconds, firstQueryMs: first.ms, secondQueryMs: second.ms, editorMb: { before, peak, after, idle }, workers: ws, workerGoneAfter: gone });
      if (voices) assert.ok(sv.speakers.length >= 2, "speakers found");
      assert.equal(sv2.model.installed, false);
      assert.equal(st2.modelInstalled, false);
      assert.ok(peak - before <= 50, `editor grew ${peak - before} MB`);
      assert.ok(gone !== null, "the worker exited after idle");
    },
  },

  {
    // add-speakers-and-caption-tools 4.1a (Windows).
    name: "speakers: a 3-file podcast analysed, one voice matched across files, rename and recolour, waveform tint, History and undo",
    timeoutMs: 40 * 60 * 1000,
    async run(ctx) {
      const { app } = ctx;
      if (!speakerVoices(ctx, "the whole flow")) return;
      const fx = speakerFixtures();
      await ensureModels(app, ["onnxruntime", "campplus-voxceleb"]);
      await newProject(app, "Podcast E2E");
      let view = await importWithButton(ctx, fx.map((f) => f.wav));
      await queueEmpty(app, "import work");
      await app.click("rail-audio");
      await app.find("speakers");
      let r0 = await revOf(app);
      await app.click("speakers-identify");
      await app.find("speaker-S1", 10 * 60 * 1000);
      assert.equal(await revOf(app), r0 + 1, "identify is one revision");
      const sv = JSON.parse(await app.invoke("speakers_view"));
      // Voice A (David) in each file: the detected speaker covering most of A's sentences.
      const byFile = fx.map((f) => {
        const m = view.media.find((x) => x.path.toLowerCase().endsWith(path.basename(f.wav).toLowerCase()));
        const ranges = sv.media[m.id]?.ranges ?? [];
        const votes = {};
        for (const t of f.ref.turns) {
          for (const [a, b, s] of ranges) {
            const o = Math.min(b, t.end) - Math.max(a, t.start);
            if (o > 0) votes[`${t.speaker}:${s}`] = (votes[`${t.speaker}:${s}`] ?? 0) + o;
          }
        }
        const best = (v) =>
          Object.entries(votes)
            .filter(([k]) => k.startsWith(`${v}:`))
            .sort((x, y) => y[1] - x[1])[0]?.[0]
            .split(":")[1];
        return { file: path.basename(f.wav), A: best("A"), B: best("B"), C: best("C"), speakers: [...new Set(ranges.map((r) => r[2]))] };
      });
      ctx.log(`    speakers ${sv.speakers.map((s) => s.id).join(", ")}; per file: ${JSON.stringify(byFile)}`);
      const aIds = new Set(byFile.map((b) => b.A));
      assert.equal(aIds.size, 1, `voice A is one speaker in all three files: ${JSON.stringify(byFile)}`);
      const host = [...aIds][0];
      assert.ok(byFile[0].B && byFile[0].B !== host && byFile[1].C && byFile[1].C !== host && byFile[0].B !== byFile[1].C, "B and C are other speakers");

      // Rename in the panel (Enter commits), recolour with the colour input.
      r0 = await revOf(app);
      const name = await app.find(`speaker-name-${host}`);
      await app.replaceText(name, "Host");
      await name.sendKeys(Key.ENTER);
      await app.waitFor(async () => JSON.parse(await app.invoke("speakers_view")).speakers.find((s) => s.id === host)?.name === "Host", "renamed");
      assert.equal(await revOf(app), r0 + 1, "rename is one revision");
      const color = await app.find(`speaker-color-${host}`);
      await app.driver.executeScript(
        `const el = arguments[0]; const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
         set.call(el, "#00ff00"); el.dispatchEvent(new Event("input", { bubbles: true })); el.dispatchEvent(new Event("change", { bubbles: true }));`,
        color,
      );
      await app.waitFor(async () => JSON.parse(await app.invoke("speakers_view")).speakers.find((s) => s.id === host)?.color === "#00ff00", "recoloured");
      assert.equal(await revOf(app), r0 + 2, "recolour is one revision");

      // Tint: the first clip's waveform shows the new colour where Host talks.
      const tint = await app.find("speakers-tint");
      if (!(await tint.isSelected())) await tint.click();
      const green = await app.waitFor(
        async () =>
          app.driver.executeScript(`
            let n = 0;
            for (const c of document.querySelectorAll('[data-testid="waveform"]')) {
              const d = c.getContext("2d").getImageData(0, 0, c.width, c.height).data;
              for (let i = 0; i < d.length; i += 4) if (d[i + 1] > 180 && d[i] < 90 && d[i + 2] < 90 && d[i + 3] > 0) n++;
            }
            return n > 50 ? n : 0;`),
        "green (Host) pixels in the waveforms",
        30000,
      );
      ctx.log(`    tint: ${green} green pixels in the waveforms`);

      // History shows both actions; each undoes on its own.
      // Newest first.
      const hist = (await app.invoke("project_history")).slice(0, 3).map((h) => h.summary);
      ctx.log(`    history: ${JSON.stringify(hist)}`);
      await app.click("history");
      await app.find("history-panel");
      const panel = await app.text("history-panel");
      await (await app.find('[data-testid="history-panel"] button[aria-label="Close"]')).click();
      await app.click("undo");
      await app.waitFor(async () => JSON.parse(await app.invoke("speakers_view")).speakers.find((s) => s.id === host)?.color !== "#00ff00", "undo recolour");
      await app.click("undo");
      await app.waitFor(async () => JSON.parse(await app.invoke("speakers_view")).speakers.find((s) => s.id === host)?.name !== "Host", "undo rename");
      await app.click("undo");
      await app.waitFor(async () => JSON.parse(await app.invoke("speakers_view")).speakers.length === 0, "undo identify");
      ctx.measure("speakers", { byFile, history: hist, tintPixels: green });
      assert.ok(/recolour speaker/.test(hist[0]) && /rename speaker/.test(hist[1]) && /identify speakers/.test(hist[2]), JSON.stringify(hist));
      assert.ok(hist.every((h) => panel.includes(h.split(" ")[0])), "the History panel lists them");
    },
  },

  {
    // add-speakers-and-caption-tools 4.2a (Windows), without the translation (see the agent flow).
    name: "captions tools: captions with a 2-line limit, an SRT imported, SRT and WebVTT exported and read back by FFmpeg with their text and times",
    timeoutMs: 20 * 60 * 1000,
    async run(ctx) {
      const { app } = ctx;
      const fx = [{ wav: speechRecording(ctx, 12) }];
      await newProject(app, "Caption Tools E2E");
      let view;
      await importWithButton(ctx, [fx[0].wav]);
      const model = await speechModel(app);
      {
        const r0 = await revOf(app);
        await app.invoke("auto_caption", { request: { itemIds: [], language: "en", model, presetId: null, replace: true, limits: { maxWords: null, maxChars: 32, maxLines: 2, maxGap: null, case: null } } });
        await app.waitFor(async () => (await app.project()).items.some((i) => i.kind === "caption"), "captions", 10 * 60 * 1000, 500);
        await queueEmpty(app, "captions job");
        assert.equal(await revOf(app), r0 + 1, "captions are one revision");
      }
      view = await app.project();
      const caps = view.items.filter((i) => i.kind === "caption").sort((a, b) => a.start - b.start);
      // Two lines at most: the caption renderer's line count is in item_detail when it is known; else 2 x 32 chars.
      const long = caps.filter((c) => (c.text ?? "").length > 64);
      ctx.log(`    ${caps.length} captions, longest ${Math.max(...caps.map((c) => (c.text ?? "").length))} chars; first: ${JSON.stringify(caps[0]?.text)}`);
      assert.equal(long.length, 0, "no caption longer than two 32-character lines");

      // Export the first caption track as SRT and WebVTT; FFmpeg's subtitle readers (used by common players) read them.
      const out = {};
      const cueLists = {};
      for (const fmt of ["srt", "vtt"]) {
        const file = path.join(ctx.out, `captions.${fmt}`);
        const written = await app.invoke("export_subtitles_file", { format: fmt, path: file, wordTimestamps: false });
        const r = spawnSync(FFMPEG, ["-v", "error", "-i", written, "-f", "srt", "-"], { encoding: "utf8" });
        assert.equal(r.status, 0, `${fmt}: ${r.stderr}`);
        const cues = r.stdout.trim().split(/\r?\n\r?\n/).map((b) => {
          const l = b.split(/\r?\n/);
          const [a, z] = l[1].split(" --> ").map((t) => {
            const [h, m, s] = t.replace(",", ".").split(":").map(Number);
            return h * 3600 + m * 60 + s;
          });
          return { start: a, end: z, text: l.slice(2).join(" ") };
        });
        out[fmt] = cues.length;
        cueLists[fmt] = cues;
        // The exported track: the caption track with one caption per cue.
        const all = (await app.project()).items.filter((i) => i.kind === "caption");
        const byTrack = Object.values(Object.groupBy(all, (i) => i.trackId)).map((l) => l.sort((a, b) => a.start - b.start));
        const firstTrack = byTrack.find((l) => l.length === cues.length);
        assert.ok(firstTrack, `${fmt}: a caption track with ${cues.length} captions (tracks: ${byTrack.map((l) => l.length)})`);
        for (let i = 0; i < cues.length; i++) {
          assert.ok(Math.abs(cues[i].start - firstTrack[i].start) < 0.002 && Math.abs(cues[i].end - firstTrack[i].end) < 0.002, `${fmt} cue ${i} times`);
          assert.equal(cues[i].text.replace(/\s+/g, " ").trim(), (firstTrack[i].text ?? "").replace(/\s+/g, " ").trim(), `${fmt} cue ${i} text`);
        }
        ctx.log(`    ${fmt}: ${cues.length} cues read back by FFmpeg with matching text and times (${written})`);
      }
      // Burnt in by FFmpeg's subtitles filter (libass, the renderer of mpv and many other players): text in every cue,
      // and every frame between cues empty.
      const burns = {};
      for (const fmt of ["srt", "vtt"]) {
        const b = burnGaps(ctx.out, `captions.${fmt}`, cueLists[fmt]);
        burns[fmt] = b;
        ctx.log(`    ${fmt} burnt in with libass: ${JSON.stringify(b)}`);
        assert.deepEqual(b.cuesWithoutText, [], `${fmt}: every cue shows text`);
        assert.deepEqual(b.gapFramesWithText, [], `${fmt}: every gap frame is empty`);
      }
      // An SRT file imported as its own caption track.
      const srt = path.join(ctx.work, "imported.srt");
      fs.writeFileSync(srt, "1\r\n00:00:01,000 --> 00:00:02,500\r\nImported line one\r\n\r\n2\r\n00:00:03,000 --> 00:00:04,250\r\nImported line two\r\n\r\n");
      const r1 = await revOf(app);
      view = await app.invoke("import_subtitles_file", { path: srt });
      assert.equal(await revOf(app), r1 + 1, "import is one revision");
      const imported = view.items.filter((i) => i.kind === "caption" && /^Imported line/.test(i.text ?? ""));
      assert.equal(imported.length, 2);
      assert.deepEqual(imported.map((i) => [i.start, i.end]), [[1, 2.5], [3, 4.25]]);

      ctx.measure("captionTools", { captions: caps.length, exported: out, burns });
    },
  },

  {
    // add-speakers-and-caption-tools 4.3.
    name: "speakers over MCP: an agent renames a speaker through timeline.tsx, styles a keyword and exports subtitles; the app shows it live",
    timeoutMs: 30 * 60 * 1000,
    async run(ctx) {
      const { app } = ctx;
      if (!speakerVoices(ctx, "the whole flow")) return;
      const fx = speakerFixtures();
      await ensureModels(app, ["onnxruntime", "campplus-voxceleb"]);
      const project = "Speakers MCP E2E";
      await newProject(app, project);
      await importWithButton(ctx, [fx[0].wav]);
      const model = await speechModel(app);
      await app.invoke("auto_caption", { request: { itemIds: [], language: "en", model, presetId: null, replace: true, limits: null } });
      await app.waitFor(async () => (await app.project()).items.some((i) => i.kind === "caption"), "captions", 10 * 60 * 1000, 500);
      await queueEmpty(app, "captions job");
      await app.invoke("speakers_edit", { tool: "identify_speakers", args: "{}" });
      await app.click("rail-audio");
      await app.find("speaker-S1", 60000);
      const mcp = startMcp(ctx, ["--project", project]);
      const log = {};
      try {
        await mcp.init("e2e speakers agent");
        const print = async () => (await mcp.request("tools/call", { name: "print_timeline", arguments: {} })).content.map((c) => c.text).join("\n");
        const tsx = await print();
        log.speakerLine = tsx.split("\n").find((l) => l.includes("speakers:"));
        ctx.log(`    printed speaker line: ${log.speakerLine}`);
        assert.ok(log.speakerLine, "timeline.tsx prints the speakers");
        const rev = Number(/rev[=: "]+(\d+)/.exec(tsx)?.[1]);
        const renamed = log.speakerLine.replace(/S1 "[^"]*"/, 'S1 "Narrator"');
        const t0 = Date.now();
        let res = await mcp.raw("apply_timeline", { edits: [{ oldText: log.speakerLine, newText: renamed }], rev });
        log.renameApply = JSON.stringify(res.structuredContent ?? res.content).slice(0, 300);
        assert.ok(!res.isError, log.renameApply);
        await app.waitFor(async () => {
          for (const el of await app.all('input[data-testid^="speaker-name-"]')) if ((await el.getAttribute("value")) === "Narrator") return true;
          return false;
        }, "the Speakers panel shows Narrator", 30000, 50);
        log.renameLiveMs = Date.now() - t0;
        // Style a keyword: the agent colours and scales the second word of the first caption (textSpans). A caption
        // prints over several lines: its id line, then attributes such as captionText.
        const tsx2 = await print();
        const lines = tsx2.split("\n");
        const at = lines.findIndex((l) => l.trim().startsWith("captionText="));
        assert.ok(at > 0, `a caption in:\n${tsx2.slice(0, 1500)}`);
        const capLine = lines[at];
        const id = /id="([^"]+)"/.exec(lines.slice(0, at).reverse().find((l) => l.trim().startsWith("id=")))[1];
        const indent = /^\s*/.exec(capLine)[0];
        const styled = `${capLine}\n${indent}textSpans={[{from: 1, to: 1, color: "#ffdd00", scale: 1.4}]}`;
        const t1 = Date.now();
        res = await mcp.raw("apply_timeline", { edits: [{ oldText: capLine, newText: styled }], rev: Number(/rev[=: "]+(\d+)/.exec(tsx2)?.[1]) });
        log.styleApply = JSON.stringify(res.structuredContent ?? res.content).slice(0, 300);
        assert.ok(!res.isError, log.styleApply);
        const spans = await app.waitFor(async () => {
          const d = JSON.parse(await app.invoke("item_detail", { id }));
          return d.textSpans?.length ? d.textSpans : null;
        }, "the keyword style in the app", 30000, 50);
        log.styleLiveMs = Date.now() - t1;
        log.spans = spans;
        ctx.log(`    keyword styled on ${id}: ${JSON.stringify(spans)} (${log.styleLiveMs} ms to the app)`);
        const out = path.join(ctx.out, "agent-subtitles.vtt");
        log.export = JSON.stringify(await mcp.call("export_subtitles", { out, wordTimestamps: true })).slice(0, 200);
        assert.ok(fs.existsSync(out), "the agent wrote the subtitles");
      } finally {
        mcp.close();
      }
      ctx.measure("speakersMcp", log);
    },
  },

  {
    // add-background-tasks-and-media-derivatives 7.1a (Windows).
    name: "background 4K: a 60 s 4K 10-bit clip plays while P3 footage indexing runs; dropped frames against a quiet run",
    timeoutMs: 30 * 60 * 1000,
    async run(ctx) {
      const { app } = ctx;
      // The flow is the measurement: dropped frames of 4K playback with indexing against a quiet run, a budget for a
      // computer with a GPU (the CPU compositor of a runner drops most frames even in the quiet run).
      const hw = await hardwareGpu(app);
      if (!hw.gpu) {
        ctx.skip(`the whole flow, a performance budget (${hw.reason})`);
        return;
      }
      // P3 work: footage indexing (the visual search model in the shared model worker) over 200 small files and the
      // 4K clip. The person's pause holds it for the quiet run; playback pauses it in the default run; "run anyway"
      // keeps it running during playback.
      await ensureModels(app, ["onnxruntime", "siglip2-base"]);
      const clip = uhd10(62);
      const bulk = bulkFiles();
      await newProject(app, "Background 4K");
      const status = await app.invoke("media_index_status");
      assert.ok(status.available, "visual search is offered in this build (release builds need OVE_VISUAL_SEARCH=1)");
      await app.invoke("pause_tasks", { paused: true });
      let view;
      await importWithButton(ctx, [clip], 120000);
      await app.invoke("import_media", { paths: bulk });
      view = await app.project();
      ctx.log(`    import: ${view.media.length} media; 4K clip ${view.media.find((m) => samePath(m.path, clip))?.width}x${view.media.find((m) => samePath(m.path, clip))?.height}`);
      // Thumbnails and skim sheets first; indexing is what stays.
      await app.invoke("pause_tasks", { paused: false });
      await app.waitFor(async () => (await openTasks(app)).every((t) => t.kind === "media-index"), "derivative work to finish", 20 * 60 * 1000, 500);
      const pending = async () => (await openTasks(app)).filter((t) => t.kind === "media-index").length;
      const runs = {};
      const sampler = () => {
        const states = {};
        return {
          states,
          async tick() {
            for (const t of await openTasks(app)) if (t.kind === "media-index") states[t.state] = (states[t.state] ?? 0) + 1;
          },
        };
      };

      // Quiet: indexing held by the person's pause.
      await app.invoke("pause_tasks", { paused: true });
      await sleep(2000);
      runs.quiet = { ...(await playFor(app, 60000)), indexTasksLeft: await pending() };
      ctx.log(`    quiet (indexing held), 60 s: ${JSON.stringify(runs.quiet)}`);
      await app.invoke("pause_tasks", { paused: false });

      // Default: indexing runs until playback starts, then pauses for it.
      await app.waitFor(async () => (await openTasks(app)).some((t) => t.kind === "media-index" && t.state === "running"), "indexing running", 60000, 200);
      let s = sampler();
      runs.paused = { ...(await playFor(app, 60000, () => s.tick())), taskSamples: s.states, indexTasksLeft: await pending() };
      ctx.log(`    indexing queued, paused for playback, 60 s: ${JSON.stringify(runs.paused)}`);

      // Run anyway: indexing keeps running during playback (the strongest case).
      await app.invoke("run_anyway", { reason: "playback", on: true });
      try {
        s = sampler();
        const left = await pending();
        runs.running = { ...(await playFor(app, 60000, () => s.tick())), taskSamples: s.states, indexTasksBefore: left, indexTasksLeft: await pending() };
        ctx.log(`    indexing running during playback (run anyway), 60 s: ${JSON.stringify(runs.running)}`);
      } finally {
        await app.invoke("run_anyway", { reason: "playback", on: false });
      }
      for (const t of await openTasks(app)) await app.invoke("cancel_task", { id: t.id }).catch(() => {});
      ctx.measure("background4k", runs);
      assert.ok(runs.quiet.presented > 0, "frames were presented");
      assert.ok((runs.running.taskSamples.running ?? 0) > 0, "indexing ran during playback");
    },
  },

  {
    // add-background-tasks-and-media-derivatives 7.2a (Windows).
    name: "background export: an export started under heavy background load (proxies, skim sheets, captions) starts within 1 s",
    timeoutMs: 40 * 60 * 1000,
    async run(ctx) {
      const { app } = ctx;
      // The flow is the measurement: the 1 s budget under a load of 4K proxies and captions is set for a computer
      // with a GPU. Exports themselves are checked by the export flows on every computer.
      const hw = await hardwareGpu(app);
      if (!hw.gpu) {
        ctx.skip(`the whole flow, a performance budget (${hw.reason})`);
        return;
      }
      const clips = [0, 1, 2, 3, 4, 5].map((v) => uhd10(8, v + 10));
      const speech = makeSpeech(
        path.join(ctx.work, "speech-load.wav"),
        Array.from({ length: 6 }, (_, i) => `Section ${i + 1}. The export must start at once even while this speech is being transcribed in the background.`).join(" "),
      );
      const project = "Export Under Load";
      await newProject(app, project);
      let view = await importWithButton(ctx, [...clips, speech]);
      const speechItem = view.items.find((i) => i.trackId !== "t_main");
      await queueEmpty(app, "import work to finish");
      const model = await speechModel(app);
      const rows = [];
      for (let round = 0; round < 3; round++) {
        // Heavy load: proxies for six 4K 10-bit files (decode + encode), skim sheets rebuilt, and a captions job.
        await app.invoke("clear_cache", { kind: "proxies" }).catch(() => {});
        await app.invoke("clear_cache", { kind: "skim" }).catch(() => {});
        await app.invoke("clear_cache", { kind: "transcripts" }).catch(() => {});
        await app.invoke("set_use_proxies", { on: false });
        await app.invoke("set_use_proxies", { on: true });
        const loop = captionsLoop(app, [speechItem.id], model);
        await loop.tick();
        const busy = await app.waitFor(
          async () => {
            const t = await openTasks(app);
            return t.filter((x) => x.state === "running").length >= 2 ? t : null;
          },
          "two or more background tasks running",
          120000,
          100,
        );
        await sleep(2000);
        const load = (await openTasks(app)).map((t) => `${t.kind}:${t.state}`);
        // The export dialog's Start (a debug build answers its save dialog from OVE_E2E_DIALOGS; a release build shows
        // the real one, so there the preset is queued through the command the dialog calls), then the job's states.
        let t0;
        if (release(ctx)) {
          const opts = await app.invoke("export_options");
          const preset = opts.presets.find((p) => /youtube 1080p/i.test(p.name));
          assert.ok(preset, `a YouTube 1080p preset: ${opts.presets.map((p) => p.name)}`);
          t0 = Date.now();
          await app.invoke("queue_export", { form: preset.form, path: path.join(ctx.work, `load-${round}.mp4`) });
        } else {
          await app.click("open-export");
          await app.find("export-dialog");
          await app.find("export-presets", 30000);
          await app.click("export-preset-youtube-1080p");
          await app.waitFor(async () => (await app.exists("export-summary")) && (await app.text("export-summary")), "the settings checked");
          t0 = Date.now();
          await app.click("export-start");
        }
        let running = null;
        let firstFrame = null;
        let job = null;
        while (Date.now() - t0 < 60000 && firstFrame === null) {
          const jobs = await app.invoke("export_jobs");
          job = jobs.filter((j) => j.projectName === project).sort((a, b) => (b.createdAt ?? 0) - (a.createdAt ?? 0))[0];
          if (job?.status === "running" && running === null) running = Date.now() - t0;
          if (job && (job.frame > 0 || job.status === "done") && firstFrame === null) firstFrame = Date.now() - t0;
          if (job?.status === "failed") throw new Error(`export failed: ${job.error}`);
          await sleep(10);
        }
        const during = await app.invoke("list_tasks");
        const row = {
          round,
          busyBefore: busy.length,
          load,
          runningMs: running,
          firstFrameMs: firstFrame,
          backgroundPaused: during.paused.map((p) => p.reason),
          backgroundStates: during.tasks.filter((t) => t.kind !== "export").map((t) => t.state),
        };
        rows.push(row);
        ctx.log(`    round ${round + 1}: ${JSON.stringify(row)}`);
        if (job && ["queued", "running"].includes(job.status)) await app.invoke("cancel_export_job", { id: job.id }).catch(() => {});
        await app.waitFor(async () => !(await app.exists("export-start")) || true, "");
        if (await app.exists("export-dialog")) {
          await (await app.find('[data-testid="export-dialog"] button[aria-label="Close"]').catch(() => null))?.click();
          if (await app.exists("export-dialog")) await app.keys(Key.ESCAPE);
        }
        for (const t of await openTasks(app)) await app.invoke("cancel_task", { id: t.id }).catch(() => {});
        await app.invoke("set_use_proxies", { on: false });
        await sleep(1000);
      }
      ctx.measure("exportUnderLoad", rows);
      for (const r of rows) assert.ok(r.runningMs !== null && r.runningMs <= 1000, `export running within 1 s (${r.runningMs} ms)`);
    },
  },

  {
    // add-background-tasks-and-media-derivatives 7.3a (Windows).
    name: "background 200 files: import, skim, proxies, relink the moved folder, reopen; derived data reused, first tile, idle memory regression check",
    timeoutMs: 60 * 60 * 1000,
    async run(ctx) {
      const { app } = ctx;
      const t0 = Date.now();
      const src = path.dirname(bulkFiles()[0]);
      ctx.log(`    200 files ready (${((Date.now() - t0) / 1000).toFixed(0)} s to make or find)`);
      // The project imports a copy in a folder of its own, which is moved later.
      const folderA = path.join(ctx.work, "footage-a");
      const folderB = path.join(ctx.work, "footage-b");
      fs.rmSync(folderA, { recursive: true, force: true });
      fs.rmSync(folderB, { recursive: true, force: true });
      fs.cpSync(src, folderA, { recursive: true });
      const files = fs.readdirSync(folderA).sort().map((n) => path.join(folderA, n));
      assert.equal(files.length, 200);

      const project = "Bulk 200";
      await newProject(app, project);
      const ti = Date.now();
      let view = await importWithButton(ctx, files, 10 * 60 * 1000);
      const importSeconds = (Date.now() - ti) / 1000;
      ctx.log(`    import of 200 files: ${importSeconds.toFixed(1)} s to the media list`);
      const bundle = view.bundle;
      await app.invoke("set_use_proxies", { on: true });
      const derivedSeconds = await queueEmpty(app, "thumbnails, skim sheets and proxies for 200 files");
      view = await app.project();
      const withSkim = view.media.filter((m) => m.skim).length;
      const d1 = derived(bundle);
      const counts = (d) => ({ thumbs: Object.keys(d.thumbs).length, skim: Object.keys(d.skim).length, proxies: Object.keys(d.proxies).length });
      ctx.log(`    derived data after ${derivedSeconds.toFixed(0)} s: ${JSON.stringify(counts(d1))}; media with a skim sheet: ${withSkim}`);

      // Skim: a pointer move over each of 40 thumbnails; time from the move to the next frame with the tile set.
      if (!(await app.exists("import"))) await app.click("rail-media");
      const skim = await app.driver.executeAsyncScript(`
        const cb = arguments[arguments.length - 1];
        (async () => {
          const thumbs = [...document.querySelectorAll('[data-testid="skim-thumb"]')].filter((t) => t.querySelector('[data-testid="skim-layer"]')).slice(0, 40);
          const times = [];
          let decoded = 0;
          for (const t of thumbs) {
            t.scrollIntoView({ block: "center" });
            await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
            const layer = t.querySelector('[data-testid="skim-layer"]');
            const url = /url\\("?([^")]+)"?\\)/.exec(layer.style.backgroundImage)?.[1];
            if (url && performance.getEntriesByName(url).length) decoded++;
            const r = t.getBoundingClientRect();
            const at = { bubbles: true, clientX: r.left + r.width * 0.6, clientY: r.top + r.height / 2 };
            t.dispatchEvent(new MouseEvent("mouseover", at));
            t.dispatchEvent(new MouseEvent("mouseenter", { ...at, bubbles: false }));
            const s = performance.now();
            t.dispatchEvent(new MouseEvent("mousemove", at));
            await new Promise((r) => requestAnimationFrame(r));
            const visible = layer.style.visibility === "visible" && layer.dataset.tile !== undefined;
            times.push({ ms: performance.now() - s, visible });
            t.dispatchEvent(new MouseEvent("mouseleave", { ...at, bubbles: false }));
          }
          cb({ times, decoded, thumbs: thumbs.length });
        })().catch((e) => cb({ error: String(e) }));`);
      assert.ok(!skim.error, skim.error);
      const ms = skim.times.map((t) => t.ms).sort((a, b) => a - b);
      const q = (p) => ms[Math.min(ms.length - 1, Math.floor(p * ms.length))];
      const skimRow = {
        thumbs: skim.thumbs,
        tileShown: skim.times.filter((t) => t.visible).length,
        sheetAlreadyLoaded: skim.decoded,
        p50: Math.round(q(0.5) * 10) / 10,
        p95: Math.round(q(0.95) * 10) / 10,
        max: Math.round(ms[ms.length - 1] * 10) / 10,
      };
      ctx.log(`    skim, pointer move to the frame with the tile: ${JSON.stringify(skimRow)}`);

      // Move the folder while the project is closed (open files cannot be moved on Windows), reopen, relink by folder.
      await goHome(app);
      await sleep(2000);
      let moved = false;
      for (let i = 0; i < 30 && !moved; i++) {
        try {
          fs.renameSync(folderA, folderB);
          moved = true;
        } catch {
          await sleep(1000);
        }
      }
      assert.ok(moved, "the footage folder moved");
      view = await openFromHome(app, project);
      const offline = view.media.filter((m) => m.status !== "online").length;
      ctx.log(`    after the move: ${offline} of ${view.media.length} media offline`);
      const mcp = startMcp(ctx, ["--project", project]);
      let relink;
      const tr = Date.now();
      try {
        await mcp.init("e2e relink");
        relink = await mcp.call("relink_media", { folder: folderB });
      } finally {
        mcp.close();
      }
      await app.waitFor(
        async () => {
          const p = await app.project();
          return p.media.every((m) => m.status === "online" && m.path.startsWith(folderB)) ? p : null;
        },
        "every file online at its new place in the app",
        120000,
        250,
      );
      const relinkSeconds = (Date.now() - tr) / 1000;
      await sleep(3000);
      const afterRelinkTasks = (await app.invoke("list_tasks")).tasks.filter((t) => t.state !== "done");
      await queueEmpty(app, "work after the relink");
      const d2 = derived(bundle);
      ctx.log(`    relink: ${JSON.stringify(relink).slice(0, 200)}; ${relinkSeconds.toFixed(1)} s to online in the app; tasks after it: ${afterRelinkTasks.map((t) => `${t.kind}:${t.state}`).join(", ") || "none"}`);
      const reusedAfterRelink = sameFiles(d1, d2);

      // Reopen: the app is closed and started again, the project opened from Home.
      await ctx.restart();
      const tReopen = Date.now();
      view = await openFromHome(ctx.app, project);
      await sleep(5000);
      const reopenTasks = (await ctx.app.invoke("list_tasks")).tasks.map((t) => `${t.kind}:${t.state}`);
      await queueEmpty(ctx.app, "work after the reopen");
      const d3 = derived(bundle);
      const reusedAfterReopen = sameFiles(d1, d3);
      ctx.log(`    reopen: ${((Date.now() - tReopen) / 1000).toFixed(1)} s; tasks: ${reopenTasks.join(", ") || "none"}; skim sheets ${view.media.filter((m) => m.skim).length}`);

      // Idle memory with an empty queue, after the preview's 10 s park timeout. A regression check, not the product
      // budget (the idle-RAM budget is measured by tools/idle-memory.py; how to state it is an open owner question).
      // What is asserted: the live Rust heap (debug builds count it) and the app's private working set, each against
      // the highest value measured on the CI runner plus a margin. The working set can drop with the system's trimming
      // (under 10 MB on a CI runner once), so this catches growth, not a low reading. The committed private bytes
      // swing with the software GPU's reservations and are logged only.
      await sleep(20000);
      const pids = appPids(ctx.appPath);
      const app0 = pids.length ? privateMb(pids[0]) : null;
      const kids = pids.length ? children(pids[0]) : [];
      const webview = kids.filter((k) => /msedgewebview2/i.test(k.name));
      const wvMb = webview.map((k) => privateMb(k.pid) ?? 0).reduce((a, b) => a + b, 0);
      // The app's own split (debug builds count the Rust heap): what the rest is held by is native memory.
      const dg = await ctx.app.invoke("diagnostics");
      const mbOf = (b) => (b == null ? null : Math.round((b / 1048576) * 10) / 10);
      const ram = { appPrivateMb: app0, appPrivateBytesMb: mbOf(dg.processPrivateBytes), rustHeapMb: mbOf(dg.heapBytes), webviewPrivateMb: Math.round(wvMb), webviewProcesses: webview.length, queue: (await openTasks(ctx.app)).length };
      ctx.log(`    idle RAM, empty queue: ${JSON.stringify(ram)}`);
      const regions = JSON.parse(await ctx.app.invoke("debug_memory_regions", { collect: false }));
      ctx.log(`    committed memory by region: ${JSON.stringify(regions)}`);
      if (process.env.OVE_E2E_COLLECT_PROBE) {
        const after = JSON.parse(await ctx.app.invoke("debug_memory_regions", { collect: true }));
        const dgc = await ctx.app.invoke("diagnostics");
        ctx.log(`    after mimalloc collect: private bytes ${mbOf(dgc.processPrivateBytes)} MB; ${JSON.stringify(after.committedMb)}`);
      }
      ctx.measure("bulk200", { importSeconds, derivedSeconds, counts: counts(d1), withSkim, skim: skimRow, offline, relinkSeconds, reusedAfterRelink, reusedAfterReopen, ram, regions });
      assert.equal(withSkim, 200, "every file has a skim sheet");
      assert.ok(reusedAfterRelink, "relinking rebuilt nothing");
      assert.ok(reusedAfterReopen, "reopening rebuilt nothing");
      const hw = await hardwareGpu(ctx.app);
      if (hw.gpu) assert.ok(skimRow.p95 <= 16.7, `first tile within 16 ms (p95 ${skimRow.p95} ms)`);
      else ctx.skip(`the first-tile budget of 16 ms (p95 ${skimRow.p95} ms here; ${hw.reason})`);
      if (ram.rustHeapMb !== null) assert.ok(ram.rustHeapMb <= RUST_HEAP_LIMIT_MB, `live Rust heap ${ram.rustHeapMb} MB (regression limit ${RUST_HEAP_LIMIT_MB} MB)`);
      if (ram.appPrivateMb !== null) {
        assert.ok(ram.appPrivateMb <= RESIDENT_LIMIT_MB, `private working set ${ram.appPrivateMb} MB (regression limit ${RESIDENT_LIMIT_MB} MB)`);
      }
    },
  },
  {
    // add-timelines-nesting-and-multicam 5.1a (Windows).
    name: "timelines: a second timeline, nest and flatten, a 3-camera multicam with angle switches, fork and port, save range as media; one undo step each",
    timeoutMs: 30 * 60 * 1000,
    async run(ctx) {
      const { app } = ctx;
      const project = "Timelines E2E";
      // Three cameras of one scene: each its own picture, the same sound started 0, 0.8 and 1.6 s later.
      const master = speechRecording(ctx, 25);
      const cams = [0, 1, 2].map((k) =>
        made(`cam-${k}.mp4`, [
          "-f", "lavfi", "-i", `testsrc2=s=1280x720:r=30:d=20,hue=h=${k * 120}`, "-ss", String(k * 0.8), "-t", "20", "-i", master,
          "-map", "0:v", "-map", "1:a", "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-c:a", "aac", "-ar", "48000", "-shortest",
        ]),
      );
      let view;
      await newProject(app, project);
      await importWithButton(ctx, [cams[0], ctx.media.video]);
      const rev = () => revOf(app);
      const steps = [];
      /** Runs `act`, checks it made exactly one revision, undoes and redoes it with the app's buttons. */
      const oneStep = async (what, act, check) => {
        const r0 = await rev();
        const before = JSON.stringify((await app.project()).items.map((i) => [i.id, i.start, i.end, i.trackId]).sort());
        await act();
        await app.waitFor(async () => (await rev()) > r0, `${what}: a revision`, 120000);
        await sleep(500);
        const r1 = await rev();
        assert.equal(r1, r0 + 1, `${what} is one revision`);
        if (check) await check();
        await app.click("undo");
        await app.waitFor(async () => JSON.stringify((await app.project()).items.map((i) => [i.id, i.start, i.end, i.trackId]).sort()) === before || (await rev()) !== r1, `${what}: undone`);
        await app.click("redo");
        await app.waitFor(async () => (await app.project()).canUndo && (await app.project()).undoSummary !== null, `${what}: redone`);
        if (check) await check();
        steps.push(what);
        ctx.log(`    ${what}: one revision; undo and redo`);
      };

      // Nest two clips and flatten the nest, from the clip menu.
      view = await app.project();
      const mains = view.items.filter((i) => i.trackId === "t_main").sort((a, b) => a.start - b.start);
      assert.ok(mains.length >= 2, "two clips on Main");
      await app.click(`[data-testid="clip"][data-id="${mains[0].id}"]`);
      await ctrlClickEl(app, await app.find(`[data-testid="clip"][data-id="${mains[1].id}"]`));
      let nest;
      await oneStep("nest", () => clipMenuAt(app, mains[0].id, "nest"), async () => {
        nest = (await app.project()).items.find((i) => i.kind === "nest");
        assert.ok(nest, "a nest item");
      });
      // Another timeline from the tab bar's "+".
      await oneStep("new timeline", () => app.click('[aria-label="New timeline"]'), async () => {
        assert.equal((await app.project()).timelines.length, 3);
      });
      await app.click('[data-testid="timeline-tab"][data-id="tl_main"]').catch(() => {});

      await oneStep("flatten", () => clipMenuAt(app, nest.id, "flatten"), async () => {
        assert.ok(!(await app.project()).items.some((i) => i.kind === "nest"), "no nest after flatten");
      });

      // Multicam: the agent makes the group (create_multicam is a tool); the person switches angles in the app.
      const camView = await importWithButton(ctx, cams.slice(1));
      const camMedia = cams.map((c) => camView.media.find((m) => samePath(m.path, c)).id);
      const mcp = startMcp(ctx, ["--project", project]);
      try {
        await mcp.init("e2e timelines agent");
        await oneStep("create multicam (agent)", () => mcp.call("create_multicam", { media: camMedia, name: "Three cameras" }));
        const show = await mcp.call("show_multicam", {});
        ctx.log(`    multicam: ${JSON.stringify(show).slice(0, 300)}`);
        view = await app.project();
        const program = view.items.find((i) => i.kind === "multicam");
        assert.ok(program, "a program item");
        // The angle grid shows while the playhead is on a program item.
        const at = program.start + 2;
        await app.invoke("transport", { command: { kind: "seekFrame", frame: Math.round(at * (view.fps ?? 30)) } });
        await app.find("angle-grid", 30000);
        const angles = await app.all("angle");
        assert.equal(angles.length, 3, "three angles");
        for (const n of [2, 3]) {
          await oneStep(`angle switch to ${n}`, () => app.click(`[data-testid="angle"]:nth-child(${n})`), async () => {
            const live = await app.find('[data-testid="angle"].live');
            assert.ok(live, "a live angle");
          });
          await app.invoke("transport", { command: { kind: "seekFrame", frame: Math.round((at + 3 * (n - 1)) * (view.fps ?? 30)) } });
          await sleep(300);
        }
        const cut = await mcp.call("show_multicam", {});
        ctx.log(`    program cut after the switches: ${JSON.stringify(cut).slice(0, 400)}`);

        // Fork a saved version, change the fork, port the change back.
        await app.invoke("version_save", { name: "cut one", note: null });
        let fork;
        await oneStep("fork (agent)", async () => {
          fork = await mcp.call("fork_version", { name: "cut one", title: "Alt cut" });
        });
        const forkId = fork.timeline?.id ?? fork.id ?? (await app.project()).timelines.find((t) => t.name === "Alt cut")?.id;
        ctx.log(`    fork: ${JSON.stringify(fork).slice(0, 200)}`);
        const printed = (await mcp.request("tools/call", { name: "print_timeline", arguments: { timeline: forkId } })).content.map((c) => c.text).join("\n");
        const r = Number(/rev[=: "]+(\d+)/.exec(printed)?.[1]);
        const line = printed.split("\n").find((l) => /start=\{?[\d.]+/.test(l) && /id="/.test(l));
        const moved = line.replace(/start=\{([\d.]+)\}/, (_, v) => `start={${(Number(v) + 0.5).toFixed(3)}}`);
        assert.notEqual(moved, line, `a start to move in: ${line}`);
        const ap = await mcp.raw("apply_timeline", { timeline: forkId, rev: r, edits: [{ oldText: line, newText: moved }] });
        assert.ok(!ap.isError, JSON.stringify(ap.structuredContent ?? ap.content).slice(0, 300));
        await oneStep("port (agent)", () => mcp.call("port_version", { timeline: forkId }));
      } finally {
        mcp.close();
      }

      // Save range as media: X marks the first clip, then the range menu.
      await app.click('[data-testid="timeline-tab"][data-id="tl_main"]').catch(() => {});
      view = await app.project();
      const first = view.items.filter((i) => i.trackId === "t_main").sort((a, b) => a.start - b.start)[0];
      await app.click(`[data-testid="clip"][data-id="${first.id}"]`);
      await app.keys("x");
      await app.find("range");
      const media0 = view.media.length;
      const r0 = await rev();
      await rangeMenuAt(app, "save-range");
      await app.find("range-done", 5 * 60 * 1000);
      await app.clickText("Done", "range-media-dialog");
      await app.waitFor(async () => (await app.project()).media.length === media0 + 1, "the saved range in the media list");
      assert.equal(await rev(), r0 + 1, "save range is one revision");
      steps.push("save range as media");
      await app.click("undo");
      await app.waitFor(async () => (await app.project()).media.length === media0, "undo removes the saved media");
      ctx.log("    save range as media: one revision; undo removes it");
      ctx.measure("timelines", { steps });
    },
  },

  {
    // add-timelines-nesting-and-multicam 5.2.
    name: "timelines round trip: an MCP agent edits a second timeline while the person edits Main for 10 minutes; nothing lost, nothing crosses",
    timeoutMs: 20 * 60 * 1000,
    async run(ctx) {
      const { app } = ctx;
      const project = "Round Trip E2E";
      const minutes = Number(process.env.OVE_E2E_ROUNDTRIP_MINUTES ?? 10);
      await newProject(app, project);
      await app.invoke("timeline_new", { name: "Agent timeline", aspect: null });
      let view = await app.project();
      const t2 = view.timelines.find((t) => t.name === "Agent timeline").id;
      // Ten titles on Main for the person.
      const mainItems = Array.from({ length: 10 }, (_, i) => ({ id: `m${i}`, trackId: "t_text", type: "text", startTime: i, endTime: i + 1, textContent: `M${i}-0` }));
      await app.invoke("add_items", { itemsJson: JSON.stringify(mainItems), summary: "main titles" });
      const mcp = startMcp(ctx, ["--project", project]);
      const stats = { agent: 0, agentRebased: 0, agentRefused: 0, person: 0 };
      const want = { main: {}, t2: {} };
      for (const it of mainItems) want.main[it.id] = it.textContent;
      try {
        await mcp.init("e2e round trip");
        // Ten titles on the agent's timeline, added through its text.
        const print = async () => (await mcp.request("tools/call", { name: "print_timeline", arguments: { timeline: t2 } })).content.map((c) => c.text).join("\n");
        let src = await print();
        ctx.log(`    agent timeline as printed:\n${src.split("\n").slice(0, 12).join("\n")}`);
        // The agent adds a track with ten titles to its (empty) timeline through the timeline's text.
        const open = src.split("\n").find((l) => l.trim().startsWith("<timeline"));
        const adds = Array.from({ length: 10 }, (_, i) => `      <text id="a${i}" start={${i}} end={${i + 1}} textContent="A${i}-0" />`).join("\n");
        let res = await mcp.raw("apply_timeline", { timeline: t2, rev: Number(/rev[=: "]+(\d+)/.exec(src)?.[1]), edits: [{ oldText: open, newText: `${open}\n    <track id="t_agent" name="Agent titles" kind="video">\n${adds}\n    </track>` }] });
        assert.ok(!res.isError, `agent add: ${JSON.stringify(res.structuredContent ?? res.content).slice(0, 400)}`);
        for (let i = 0; i < 10; i++) want.t2[`a${i}`] = `A${i}-0`;

        const end = Date.now() + minutes * 60 * 1000;
        let n = 0;
        const agentLoop = (async () => {
          while (Date.now() < end) {
            n += 1;
            const id = `a${n % 10}`;
            const text = `A${n % 10}-${n}`;
            const p = await print();
            const line = textLine(p, id);
            const r = await mcp.raw("apply_timeline", { timeline: t2, rev: Number(/rev[=: "]+(\d+)/.exec(p)?.[1]), edits: [{ oldText: line, newText: line.replace(/textContent="[^"]*"/, `textContent="${text}"`) }] });
            if (r.isError) {
              stats.agentRefused += 1;
              continue;
            }
            const rec = JSON.stringify(r.structuredContent ?? {});
            if (/rebased|merged/i.test(rec)) stats.agentRebased += 1;
            want.t2[id] = text;
            stats.agent += 1;
            await sleep(400 + Math.random() * 600);
          }
        })();
        let k = 0;
        const personLoop = (async () => {
          while (Date.now() < end) {
            k += 1;
            const id = `m${k % 10}`;
            const text = `M${k % 10}-${k}`;
            await app.invoke("update_item", { id, setJson: JSON.stringify({ textContent: text }), unset: [], summary: "person edit" });
            want.main[id] = text;
            stats.person += 1;
            await sleep(300 + Math.random() * 500);
          }
        })();
        await Promise.all([agentLoop, personLoop]);
        // Final state from the app (Main) and from the agent's printed timeline (its timeline).
        const lost = [];
        for (const [id, text] of Object.entries(want.main)) {
          const d = JSON.parse(await app.invoke("item_detail", { id }));
          if ((d.textContent ?? d.text) !== text) lost.push({ id, want: text, got: d.textContent ?? d.text });
        }
        const p = await print();
        for (const [id, text] of Object.entries(want.t2)) {
          const line = textLine(p, id) ?? "";
          if (!line.includes(`textContent="${text}"`)) lost.push({ id, want: text, got: line.trim() });
        }
        // No cross-timeline change: Main holds only m*, the agent's timeline only a*.
        view = await app.project();
        const tracksOf = (tl) => new Set(view.tracks.filter((t) => (t.timelineId ?? "main") === tl).map((t) => t.id));
        const mainTracks = tracksOf("main");
        const crossed = view.items.filter((i) => (mainTracks.has(i.trackId) && i.id.startsWith("a")) || (!mainTracks.has(i.trackId) && i.id.startsWith("m")));
        const hist = await app.invoke("project_history");
        ctx.log(`    ${minutes} min: ${JSON.stringify(stats)}; revisions ${hist.length}; lost ${lost.length}; crossed ${crossed.length}`);
        ctx.measure("roundTrip", { minutes, ...stats, revisions: hist.length, lost, crossed: crossed.map((c) => c.id) });
        assert.equal(lost.length, 0, `lost edits: ${JSON.stringify(lost)}`);
        assert.equal(crossed.length, 0, "no cross-timeline changes");
      } finally {
        mcp.close();
      }
    },
  },

  {
    // improve-interchange-and-packaging 5.2a (Windows half: package here, open the copy on this OS).
    name: "package: a project with external media packaged as a folder and as a zip, the copy opened elsewhere with no offline media; MB/s",
    timeoutMs: 30 * 60 * 1000,
    async run(ctx) {
      const { app } = ctx;
      const project = "Package E2E";
      const ext = path.join(ctx.work, "external-media");
      fs.mkdirSync(ext, { recursive: true });
      const files = [uhd10(62), ...bulkFiles().slice(0, 30), speechRecording(ctx, 12)].map((f) => {
        const to = path.join(ext, path.basename(f));
        fs.copyFileSync(f, to);
        return to;
      });
      const bytes = files.reduce((s, f) => s + fs.statSync(f).size, 0);
      await newProject(app, project);
      await importWithButton(ctx, files, 5 * 60 * 1000);
      await queueEmpty(app, "import work");
      const rows = [];
      for (const zip of [false, true]) {
        const dest = path.join(ctx.work, `packaged-${zip ? "zip" : "folder"}`);
        fs.rmSync(dest, { recursive: true, force: true });
        const t0 = Date.now();
        const job = await app.invoke("queue_package", { form: { trimToUsed: false, handles: 1, includeProxies: false, zip, strict: true }, dest });
        const done = await app.waitFor(
          async () => {
            const j = (await app.invoke("export_jobs")).find((x) => x.id === job.id);
            if (j?.status === "failed") throw new Error(`package failed: ${j.error}`);
            return j?.status === "done" ? j : null;
          },
          "the package job",
          20 * 60 * 1000,
          200,
        );
        const seconds = (Date.now() - t0) / 1000;
        const copied = done.package?.bytesCopied ?? bytes;
        rows.push({ zip, seconds, mb: Math.round(copied / 1048576), mbPerSecond: Math.round((copied / 1048576 / seconds) * 10) / 10, report: done.package });
        ctx.log(`    ${zip ? "zip" : "folder"}: ${(copied / 1048576).toFixed(0)} MB in ${seconds.toFixed(1)} s (${rows.at(-1).mbPerSecond} MB/s); missing ${done.package?.missing?.length ?? "?"}`);
      }
      // The copy, in another library, opened with the originals gone: every file is found inside the package.
      const folder = rows[0].report.dest;
      // Close the project so the app lets go of the files, then take the originals away.
      await goHome(app);
      let gone = false;
      for (let i = 0; i < 30 && !gone; i++) {
        try {
          fs.renameSync(ext, `${ext}-gone`);
          gone = true;
        } catch {
          await sleep(1000);
        }
      }
      assert.ok(gone, "the original media moved away");
      const lib2 = path.join(ctx.work, "other-library");
      fs.mkdirSync(lib2, { recursive: true });
      const copy = path.join(lib2, path.basename(folder));
      fs.cpSync(folder, copy, { recursive: true });
      // Opened in the app from its new place (as Open with does), with the original files gone.
      const opened = await app.invoke("open_project", { bundle: copy });
      await sleep(3000);
      const arr = ((await app.project()) ?? opened).media;
      const offline = arr.filter((m) => m.status !== "online" || !m.path.startsWith(copy));
      ctx.log(`    copy opened in the app from ${copy}: ${opened.media.length} media, ${offline.length} offline or outside the copy`);
      await goHome(app);
      fs.renameSync(`${ext}-gone`, ext);
      ctx.measure("package", { inputMb: Math.round(bytes / 1048576), rows: rows.map((r) => Object.fromEntries(Object.entries(r).filter(([k]) => k !== "report"))), copyMedia: arr.length, offline: offline.length });
      assert.equal(offline.length, 0, "no offline media in the copy");
    },
  },
  {
    name: "offline media: a file moved while the project is closed, and one moved while it is open, show offline in the app, list_media and timeline.tsx",
    async run(ctx) {
      const { app } = ctx;
      const folder = path.join(ctx.work, "offline-media");
      fs.rmSync(folder, { recursive: true, force: true });
      fs.mkdirSync(folder, { recursive: true });
      const a = path.join(folder, "closed-move.mp4");
      const b = path.join(folder, "open-move.mp4");
      fs.copyFileSync(ctx.media.video, a);
      fs.copyFileSync(ctx.media.video, b);
      const project = `Offline check ${Date.now() % 100000}`;
      await newProject(app, project);
      let view = await importWithButton(ctx, [a, b]);
      const idOf = (file) => view.media.find((m) => path.basename(m.path) === path.basename(file))?.id;
      const [ida, idb] = [idOf(a), idOf(b)];
      assert.ok(ida && idb, "both files imported");
      const statusOf = async (id) => (await app.project()).media.find((m) => m.id === id)?.status;
      await app.waitFor(async () => (await statusOf(ida)) === "online" && (await statusOf(idb)) === "online", "both online", 30000);
      await queueEmpty(app, "thumbnails of the two files", 5 * 60 * 1000);
      const bundle = (await app.project()).bundle;
      const move = async (from, to) => {
        for (let i = 0; i < 30; i++) {
          try {
            fs.renameSync(from, to);
            return;
          } catch {
            await sleep(1000);
          }
        }
        assert.fail(`could not move ${from} (still open?)`);
      };
      const printed = (id) =>
        fs
          .readFileSync(path.join(bundle, "timeline.tsx"), "utf8")
          .split("\n")
          .find((l) => l.includes(id));

      // Closed, moved, opened again in the same session: the app had checked it online before.
      await goHome(app);
      await sleep(1000);
      await move(a, `${a}-moved`);
      let t = Date.now();
      await openFromHome(app, project);
      await app.waitFor(async () => (await statusOf(ida)) === "offline", "the file moved while closed to show offline after reopening", 10000, 100);
      const reopenMs = Date.now() - t;
      assert.equal(await statusOf(idb), "online");
      await app.waitFor(async () => /offline/.test(printed(ida) ?? ""), "timeline.tsx to print it offline", 10000, 100);
      ctx.log(`    moved while closed: offline ${reopenMs} ms after the reopen; timeline.tsx: ${printed(ida)?.trim()}`);

      // Moved while open: noticed when the person comes back to the window. The page's focus event stands for that:
      // on this shared desktop, restoring the window from another process did not give the web view the focus (no
      // focus event, document.hasFocus() false) in four runs, and minimising it broke the runner's window close.
      await move(b, `${b}-moved`);
      const backTo = async (what) => {
        await sleep(500);
        const before = { a: await statusOf(ida), b: await statusOf(idb) };
        const t0 = Date.now();
        await app.driver.executeScript("window.dispatchEvent(new Event('blur')); window.dispatchEvent(new Event('focus'))");
        await app.waitFor(what, "the check after the page got the focus back", 10000, 50);
        return { ms: Date.now() - t0, before };
      };
      const back = await backTo(async () => (await statusOf(idb)) === "offline");
      assert.equal(back.before.b, "online", "not checked until the person comes back");
      const focusMs = back.ms;
      ctx.log(`    moved while open: offline ${focusMs} ms after the page got the focus back`);

      // Agents see the same through the tools.
      const mcp = startMcp(ctx, ["--project", project]);
      try {
        await mcp.init();
        const listed = JSON.stringify(await mcp.call("list_media"));
        const rows = JSON.parse(listed);
        const flat = JSON.stringify(rows);
        assert.ok(/offline/.test(flat), `list_media reports offline media: ${flat.slice(0, 400)}`);
        ctx.log(`    list_media: ${flat.slice(0, 300)}`);
      } finally {
        mcp.close();
      }
      await app.waitFor(async () => /offline/.test(printed(idb) ?? ""), "timeline.tsx to print the second file offline", 10000, 100);
      // Back in place: online again on the next focus.
      await move(`${a}-moved`, a);
      await move(`${b}-moved`, b);
      const again = await backTo(async () => (await statusOf(ida)) === "online" && (await statusOf(idb)) === "online");
      ctx.log(`    moved back: both online ${again.ms} ms after the page got the focus back`);
      ctx.measure("offline media", { reopenMs, focusMs, onlineAgainMs: again.ms });
      await goHome(app);
    },
  },
  {
    name: "new timeline: a one-timeline project shows the tab bar; '+' adds Timeline 2 in one revision and opens its tab; undo removes it",
    async run(ctx) {
      const { app } = ctx;
      let view = await newProject(app, `One timeline ${Date.now() % 100000}`);
      assert.ok(!view.timelines, "a new project has only the main timeline");
      await app.find("timeline-tabs");
      assert.equal((await app.all("timeline-tab")).length, 1, "the Main tab");
      const r0 = await revOf(app);
      await app.click("timeline-new");
      view = await app.waitFor(async () => {
        const p = await app.project();
        return p.timelines?.length === 2 ? p : null;
      }, "a second timeline", 30000);
      assert.equal(await revOf(app), r0 + 1, "one revision");
      const made = view.timelines.find((t) => t.id !== "tl_main");
      assert.equal(made.name, "Timeline 2");
      await app.waitFor(
        async () => (await app.find(`[data-testid="timeline-tab"][data-id="${made.id}"]`).then((e) => e.getAttribute("aria-selected"))) === "true",
        "the new timeline's tab to be active",
        10000,
      );
      ctx.log(`    '+' made ${made.name} (${made.id}) as revision ${r0 + 1}; its tab is active`);
      await app.click("undo");
      await app.waitFor(async () => !(await app.project()).timelines, "undo to remove the timeline", 30000);
      await app.waitFor(async () => (await app.all("timeline-tab")).length === 1, "only the Main tab after undo", 10000);
      await goHome(app);
    },
  },
  {
    // add-desktop-shell-and-native-preview 5.4a (Windows): frame-accurate seek checked against a reference decode, on
    // a long-GOP constant-rate file and a variable-frame-rate file. Each frame carries its own number as a 12-bit
    // code, so the frame on screen is identified exactly however the viewer scales it.
    name: "transport frames: seeks show exactly the frame whose interval holds the time (long-GOP and VFR), checked against a reference decode",
    timeoutMs: 10 * 60 * 1000,
    async run(ctx) {
      const { app } = ctx;
      const files = { cfr: codedClip("cfr"), vfr: codedClip("vfr") };
      const ref = {};
      for (const [k, f] of Object.entries(files)) {
        ref[k] = referenceDecode(f);
        const wrong = ref[k].codes.findIndex((c, i) => c !== i);
        assert.equal(wrong, -1, `${k}: the reference decode reads frame ${wrong} as ${ref[k].codes[wrong]}`);
        ctx.log(`    ${k}: ${ref[k].codes.length} frames; reference decode reads every frame's code as its index; pts ${ref[k].pts.slice(0, 5).map((t) => t.toFixed(4)).join(", ")} …`);
      }
      await newProject(app, `Frames ${Date.now() % 100000}`);
      const view = await importWithButton(ctx, Object.values(files));
      const state = () => app.invoke("playback_state");
      const results = {};
      for (const [k, f] of Object.entries(files)) {
        const media = view.media.find((m) => path.basename(m.path ?? m.name ?? "") === path.basename(f) || (m.name ?? "").startsWith(path.basename(f, ".mp4")));
        const clip = view.items.find((i) => i.mediaId === media?.id && i.kind === "video") ?? view.items.find((i) => i.mediaId === media?.id);
        assert.ok(clip, `a clip of ${path.basename(f)}`);
        const el = await app.find(`[data-testid="clip"][data-id="${clip.id}"]`);
        await el.click();
        if ((await (await app.find("preview-source")).getAttribute("aria-checked")) !== "true") await app.click("preview-source");
        await app.waitFor(async () => {
          const s = await state();
          // By name: both clips have about 600 frames, so the frame count alone also matches the clip open before.
          const named = (await app.invoke("diagnostics")).mediaName === path.basename(f);
          return named && s.hasMedia && s.totalFrames > 0 && Math.abs(s.totalFrames - ref[k].codes.length) <= 1 ? s : null;
        }, `${k} in the source viewer`, 15000);
        await sleep(1000);
        const fps = (await state()).frameRate;
        const { pts } = ref[k];
        const n = ref[k].codes.length;
        // Keyframes, the frames just before and after them, B-frames in the middle of a GOP, the last frame.
        const targets = [0, 1, 59, 60, 61, 97, 133, 179, 180, 241, 299, 300, 377, 419, 455, 512, 538, 589, n - 2, n - 1].filter((x) => x < n);
        const rows = [];
        for (const frame of targets) {
          const t = (frame + 0.5) / fps;
          let want = pts.findIndex((p, i) => p <= t + 1e-9 && (i === n - 1 || pts[i + 1] > t + 1e-9));
          if (want < 0) want = n - 1;
          const p0 = await presentedCount(app);
          await app.invoke("transport", { command: { kind: "seekFrame", frame } });
          // A variable-rate file reports the frame it shows, which can be one off the frame number asked for.
          const s = await frameOnScreen(app, fps, (st) => Math.abs(st.frame - frame) <= 1, `seek to ${frame}`, p0);
          const shown = await stableCode(app);
          rows.push({ frame, t: Number(t.toFixed(4)), want, shown, state: s.frame });
        }
        // Ten steps from a seek land ten frames on.
        const p100 = await presentedCount(app);
        await app.invoke("transport", { command: { kind: "seekFrame", frame: 100 } });
        await frameOnScreen(app, fps, (st) => Math.abs(st.frame - 100) <= 1, "seek to 100", p100);
        const from = await stableCode(app);
        const pSteps = await presentedCount(app);
        for (let i = 0; i < 10; i++) await app.invoke("transport", { command: { kind: "step", frames: 1 } });
        const steppedState = await frameOnScreen(app, fps, (st) => Math.abs(st.frame - 110) <= 1 && !st.playing, "ten steps", pSteps);
        const stepped = await stableCode(app);
        // A step is one frame of the file: ten steps show the frame ten after the one shown before.
        const want110 = from + 10;
        // Plays 3 s from the start: presented, dropped and the audio/video offset.
        await app.invoke("transport", { command: { kind: "seekFrame", frame: 0 } });
        await sleep(500);
        const d0 = await app.invoke("diagnostics");
        await app.invoke("transport", { command: { kind: "play" } });
        const offsets = [];
        const end = Date.now() + 3000;
        while (Date.now() < end) {
          await sleep(250);
          const d = await app.invoke("diagnostics");
          if (d.avOffsetMs != null) offsets.push(d.avOffsetMs);
        }
        await app.invoke("transport", { command: { kind: "pause" } });
        const d1 = await app.invoke("diagnostics");
        const play = {
          presented: d1.viewer.presentedFrames - d0.viewer.presentedFrames,
          dropped: d1.droppedFrames - d0.droppedFrames,
          avOffsetMs: offsets.length ? { mean: Number((offsets.reduce((a, b) => a + Math.abs(b), 0) / offsets.length).toFixed(1)), max: Math.max(...offsets.map(Math.abs)) } : null,
          audio: d1.audioAvailable,
        };
        const bad = rows.filter((r) => r.shown !== r.want);
        results[k] = { fps, frames: n, seeks: rows.length, wrong: bad, stepped: { want: want110, shown: stepped, state: steppedState.frame }, play };
        ctx.log(`    ${k} (${fps.toFixed(3)} fps, ${n} frames): ${rows.length - bad.length}/${rows.length} seeks show the expected frame${bad.length ? `; wrong: ${JSON.stringify(bad)}` : ""}`);
        ctx.log(`      seeks: ${rows.map((r) => `${r.frame}->${r.shown}`).join(" ")}`);
        ctx.log(`      10 steps from frame ${from}: frame ${stepped} (expected ${want110}, transport frame ${steppedState.frame}); 3 s play: ${JSON.stringify(play)}`);
        await app.click("preview-timeline");
      }
      ctx.measure("transportFrames", results);
      for (const [k, r] of Object.entries(results)) {
        assert.equal(r.wrong.length, 0, `${k}: every seek shows the frame whose interval holds the time`);
        assert.equal(r.stepped.shown, r.stepped.want, `${k}: ten steps`);
      }
      await goHome(app);
    },
  },
  {
    // add-desktop-shell-and-native-preview 5.2a/5.3a (Windows): what the screen shows for the viewer layering in use
    // (OVE_VIEWER_LAYERING=below|above|stream for the run): the picture in the viewer rectangle, and a menu opened over
    // the viewer (visible when its pixels differ from the same place with the menu closed).
    name: "viewer layering: the picture in the viewer and a menu over it, captured from the screen with the window in front",
    async run(ctx) {
      const { app } = ctx;
      // A measurement on the real screen of a desktop: run alone with OVE_VIEWER_LAYERING set, once per candidate.
      if (!WINDOWS || !process.env.OVE_VIEWER_LAYERING) {
        ctx.log("    skipped: set OVE_VIEWER_LAYERING=below|above|stream to measure a layering candidate");
        return;
      }
      await newProject(app, `Layering ${Date.now() % 100000}`);
      await importWithButton(ctx, [ctx.media.video]);
      await app.invoke("transport", { command: { kind: "seekFrame", frame: 45 } });
      const backend = (await app.invoke("app_info")).viewerBackend;
      await sleep(2500);
      const front = frontWindow(ctx);
      ctx.log(`    backend ${backend}; window: ${front}`);
      try {
        // Topmost is what the capture needs (nothing covers the window); Windows may refuse the foreground to a
        // background process while the person works in another window.
        if (!/front=True/i.test(front)) ctx.log("    (the window is topmost but not the foreground window)");
        await sleep(1000);
        const rectOf = (sel) =>
          app.driver.executeScript(
            `const r = document.querySelector(arguments[0]).getBoundingClientRect(); const d = devicePixelRatio;
             return [Math.round(r.left * d), Math.round(r.top * d), Math.round(r.width * d), Math.round(r.height * d)];`,
            sel,
          );
        const v = await rectOf('[data-testid="viewer-rect"]');
        const pic = screenRect(ctx, v, `layering-${backend}-viewer.png`);
        const page = backend === "stream" ? await app.driver.executeScript(`const c = document.querySelector('[data-testid="viewer-canvas"]'); return c ? [c.width, c.height] : null;`) : null;
        const el = await app.find("viewer-rect");
        await app.driver.actions().contextClick(el).perform();
        await app.find("context-menu");
        await sleep(600);
        const m = await rectOf('[data-testid="context-menu"]');
        const overlaps = m[0] < v[0] + v[2] && m[0] + m[2] > v[0] && m[1] < v[1] + v[3] && m[1] + m[3] > v[1];
        const open = screenRect(ctx, m, `layering-${backend}-menu-open.png`);
        // Closed by choosing "Zoom to fit" (the zoom is already fit, so the picture stays as it was).
        await app.driver.executeScript("document.querySelector('[data-testid=\"context-menu\"] [role=\"menuitem\"], [data-testid=\"context-menu\"] button').click()");
        await app.waitGone("context-menu", 5000);
        await sleep(600);
        const closed = screenRect(ctx, m, `layering-${backend}-menu-closed.png`);
        const diff = gridDiff(open.grid, closed.grid);
        const row = {
          backend,
          viewerRect: v,
          viewerColours: pic.colours,
          canvas: page,
          menuRect: m,
          menuOverViewer: overlaps,
          menuDiff: Number(diff.toFixed(1)),
          menuVisible: diff > 8,
        };
        ctx.log(`    ${JSON.stringify(row)}`);
        if (backend === "stream") {
          // A scale change (as when the window moves to a display at 125 %): the page's pixel ratio changes, and the
          // streamed frame must follow at the new physical size and still fill the viewer rectangle.
          const sizes = [];
          let lastScale = null;
          for (const scale of [1.25, 1]) {
            await app.cdp("Emulation.setDeviceMetricsOverride", { width: 0, height: 0, deviceScaleFactor: scale, mobile: false });
            const s = await app.waitFor(
              async () => {
                const r = await app.driver.executeScript(`
                  const v = document.querySelector('[data-testid="viewer-rect"]').getBoundingClientRect();
                  const c = document.querySelector('[data-testid="viewer-canvas"]');
                  const b = c.getBoundingClientRect();
                  return { dpr: devicePixelRatio, rect: [v.width, v.height], canvas: [c.width, c.height], box: [b.left - v.left, b.top - v.top, b.width - v.width, b.height - v.height] };`);
                const want = [Math.round(r.rect[0] * scale), Math.round(r.rect[1] * scale)];
                lastScale = { ...r, want };
                return Math.abs(r.dpr - scale) < 1e-3 && Math.abs(r.canvas[0] - want[0]) <= 1 && Math.abs(r.canvas[1] - want[1]) <= 1 ? { ...r, want } : null;
              },
              `the streamed frame at ${scale}x`,
              10000,
            ).catch((e) => {
              throw new Error(`${e.message}; last ${JSON.stringify(lastScale)}`);
            });
            sizes.push(s);
          }
          await app.cdp("Emulation.clearDeviceMetricsOverride");
          row.scaleChange = sizes;
          ctx.log(`    scale change: ${JSON.stringify(sizes)}`);
          for (const s of sizes) assert.ok(s.box.every((d) => Math.abs(d) <= 1), `the canvas fills the viewer rectangle at ${s.dpr}x`);
        }
        ctx.measure(`layering-${backend}`, row);
        assert.ok(overlaps, "the menu opens over the viewer");
      } finally {
        frontWindow(ctx, true);
      }
      await goHome(app);
    },
  },
];

/**
 * A 640x360 30 fps long-GOP H.264 clip (GOP 60, 3 B-frames, 20 s) whose frames show their own number as a 12-bit code
 * (12 vertical stripes, least significant bit on the left; dark grey 0, light grey 1). `vfr` gives it irregular
 * timestamps like a phone recording (600 timescale, frames 0, 12 or 24 ms late in turn) and no B-frames.
 */
function codedClip(kind) {
  const code = "color=c=gray:s=640x360:r=30:d=20,format=yuv420p,geq=lum='64+160*mod(floor(N/pow(2\\,floor(X*12/W)))\\,2)':cb=128:cr=128";
  const tone = ["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=20"];
  if (kind === "cfr") {
    return made("coded-cfr.mp4", ["-f", "lavfi", "-i", code, ...tone, "-c:v", "libx264", "-g", "60", "-bf", "3", "-crf", "12", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"]);
  }
  return made("coded-vfr.mp4", [
    "-f", "lavfi", "-i", code, ...tone,
    "-vf", "settb=1/600,setpts=(N/30+0.012*mod(N\\,3))/TB", "-fps_mode", "passthrough",
    "-enc_time_base", "1/600", "-video_track_timescale", "600",
    "-c:v", "libx264", "-bf", "0", "-g", "60", "-crf", "12", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest",
  ]);
}

/** The reference decode of a coded clip with the fixture FFmpeg: each decoded frame's code and presentation time. */
function referenceDecode(file) {
  const probe = FFMPEG.replace(/ffmpeg(\.exe)?$/i, (m, e) => `ffprobe${e ?? ""}`);
  const p = spawnSync(probe, ["-v", "error", "-select_streams", "v:0", "-show_entries", "frame=best_effort_timestamp_time", "-of", "csv=p=0", file], { encoding: "utf8" });
  assert.equal(p.status, 0, p.stderr);
  const pts = p.stdout.trim().split(/\r?\n/).map(Number);
  const r = spawnSync(FFMPEG, ["-v", "error", "-i", file, "-fps_mode", "passthrough", "-vf", "crop=iw:ih/2,scale=12:1:flags=area,format=gray", "-f", "rawvideo", "-"], { maxBuffer: 1 << 24 });
  assert.equal(r.status, 0, String(r.stderr));
  const codes = [];
  for (let i = 0; i + 12 <= r.stdout.length; i += 12) {
    let c = 0;
    for (let b = 0; b < 12; b++) if (r.stdout[i + b] > 144) c |= 1 << b;
    codes.push(c);
  }
  return { pts, codes };
}

/** The code of the frame in the viewer canvas, read twice 120 ms apart until both reads agree (null: no picture). */
/** The viewer's count of presented frames. */
async function presentedCount(app) {
  return (await app.invoke("diagnostics")).viewer.presentedFrames;
}

/**
 * Waits until the viewer presented a frame after `since` (its presented count before the command), the transport
 * state passes `ok`, and the viewer shows that state's frame: the frame last presented is the transport's frame, and
 * the page painted the newest picture the viewer published. The transport reports a seek's position at once, before
 * its frame is decoded and shown, and the state read just after a command can still be the one before it. Returns the
 * state.
 */
async function frameOnScreen(app, fps, ok, what, since) {
  let last = null;
  return app
    .waitFor(async () => {
      const st = await app.invoke("playback_state");
      const v = (await app.invoke("diagnostics")).viewer;
      const painted = Number(await app.driver.executeScript(`return document.querySelector('[data-testid="viewer-canvas"]')?.dataset.seq ?? "0"`));
      last = { frame: st.frame, frameTime: v.frameTime, streamSeq: v.streamSeq, painted, presented: v.presentedFrames };
      // The frame index as the engine computes it (`frame_index`: a frame start can sit up to 1 µs early).
      const shown = v.frameTime != null && Math.floor(((Math.round(v.frameTime * 1e6) + 1) * fps) / 1e6) === st.frame;
      return v.presentedFrames > since && ok(st) && shown && painted >= v.streamSeq ? st : null;
    }, what, 10000, 50)
    .catch((e) => {
      throw new Error(`${e.message}; last ${JSON.stringify(last)}`);
    });
}

async function stableCode(app, timeout = 4000) {
  const read = () =>
    app.driver.executeScript(`
      const c = document.querySelector('[data-testid="viewer-canvas"]');
      if (!c || !c.width) return null;
      const g = c.getContext("2d"), y = Math.floor(c.height / 2), row = g.getImageData(0, y, c.width, 1).data;
      let l = -1, r = -1;
      for (let x = 0; x < c.width; x++) if (Math.max(row[x * 4], row[x * 4 + 1], row[x * 4 + 2]) > 30) { if (l < 0) l = x; r = x; }
      if (l < 0) return null;
      const w = r - l + 1;
      let code = 0;
      for (let b = 0; b < 12; b++) {
        const x = Math.floor(l + (b + 0.5) * w / 12);
        const d = g.getImageData(x - 1, y - 1, 3, 3).data;
        let s = 0; for (let i = 0; i < d.length; i += 4) s += d[i];
        if (s / 9 > 150) code |= 1 << b;
      }
      return code;`);
  const end = Date.now() + timeout;
  let a = await read();
  while (Date.now() < end) {
    await sleep(120);
    const b = await read();
    if (b !== null && b === a) return b;
    a = b;
  }
  return a;
}

/** A capture of a rectangle of the app window's client area (physical pixels) from the screen (lib/screen-rect.ps1). */
function screenRect(ctx, [x, y, w, h], name) {
  const pid = appPids(ctx.appPath)[0];
  const script = path.join(path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1")), "lib", "screen-rect.ps1");
  const r = spawnSync(
    "powershell",
    ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", script, "-Id", String(pid), "-X", String(x), "-Y", String(y), "-W", String(w), "-H", String(h), "-Save", path.join(ctx.out, name)],
    { encoding: "utf8" },
  );
  assert.equal(r.status, 0, `screen capture of ${JSON.stringify([x, y, w, h])}: ${r.stderr}`);
  return JSON.parse(r.stdout.trim());
}

/** Mean absolute difference between two 16x16 colour grids (0–255). */
function gridDiff(a, b) {
  let s = 0;
  for (let i = 0; i < a.length; i++) for (let c = 0; c < 3; c++) s += Math.abs(a[i][c] - b[i][c]);
  return s / (a.length * 3);
}

/** The test media makers, for preparing the cache ahead of a run. */
export const VERIFY_MEDIA = { bulkFiles, uhd10, speakerFixtures };
