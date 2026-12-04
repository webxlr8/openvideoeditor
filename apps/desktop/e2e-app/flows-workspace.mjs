// End-to-end flows of add-workspace-modes-and-background-access (Windows halves of 1.2, 3.1, 6.1, 7.1 and 8.1-8.4).
// They run in the real app like the other flows (run.mjs); numbers are logged and kept in summary.json.
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import path from "node:path";
import readline from "node:readline";

import { Key, sleep } from "./lib/session.mjs";
import { appRunning, captureScreen, closeAppWindow, edgeEnergy, pngSize } from "./lib/support.mjs";

/** One request over the app's control link (`<library>/.ove-control.json`), as `ove` sends it. */
function control(ctx, method, params = {}) {
  const ep = JSON.parse(fs.readFileSync(path.join(ctx.library, ".ove-control.json"), "utf8"));
  return new Promise((resolve, reject) => {
    const s = net.connect(ep.port, "127.0.0.1");
    let buf = "";
    s.setTimeout(30000, () => {
      s.destroy();
      reject(new Error(`${method}: no answer`));
    });
    s.on("data", (d) => {
      buf += d;
      const nl = buf.indexOf("\n");
      if (nl < 0) return;
      s.end();
      const m = JSON.parse(buf.slice(0, nl));
      if (m.ok) resolve(m.result);
      else reject(Object.assign(new Error(`${m.error.code}: ${m.error.message}`), { code: m.error.code }));
    });
    s.on("error", reject);
    s.write(`${JSON.stringify({ token: ep.token, method, params })}\n`);
  });
}

function ove(ctx, ...args) {
  return spawnSync(ctx.ove, ["--library", ctx.library, ...args], { env: ctx.env, encoding: "utf8", timeout: 120000 });
}

/** An `ove mcp` session (JSON-RPC over stdio) as an external agent runs it. */
function mcp(ctx) {
  const child = spawn(ctx.ove, ["--library", ctx.library, "mcp"], { env: ctx.env, stdio: ["pipe", "pipe", "ignore"] });
  const lines = readline.createInterface({ input: child.stdout });
  const waiting = [];
  lines.on("line", (l) => waiting.shift()?.(JSON.parse(l)));
  let id = 0;
  const request = (method, params) =>
    new Promise((resolve) => {
      waiting.push(resolve);
      id += 1;
      child.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", id, method, params })}\n`);
    });
  return {
    async init() {
      await request("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "e2e agent", version: "1" } });
      child.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", method: "notifications/initialized" })}\n`);
    },
    call: async (name, args) => (await request("tools/call", { name, arguments: args })).result,
    close: () => {
      child.stdin.end();
      child.kill();
    },
  };
}

async function newProject(app, name) {
  if (await app.exists("go-home")) await app.click("go-home");
  await app.find("home");
  await app.click("nav-home");
  await app.click("home-blank");
  await app.find("editor");
  await app.click("project-name");
  const input = await app.find("input.project-name-input");
  await app.replaceText(input, name);
  await input.sendKeys(Key.ENTER);
  await app.waitFor(async () => (await app.text("project-name")) === name, `project renamed to ${name}`, 30000);
}

async function importFile(ctx, file) {
  const { app } = ctx;
  fs.writeFileSync(path.join(ctx.dialogs, "open.txt"), file);
  if (!(await app.exists("import"))) await app.click("rail-media");
  await app.click("import");
  await app.waitFor(async () => (await app.count("clip")) > 0, "the clip on the timeline", 120000);
  fs.rmSync(path.join(ctx.dialogs, "open.txt"), { force: true });
}

const diag = async (app) => {
  const d = await app.invoke("diagnostics");
  return { dropped: d.droppedFrames ?? 0, presented: d.viewer?.presentedFrames ?? 0 };
};

/** Plays for `ms` and returns the presented and dropped frames meanwhile. */
async function playFor(app, ms) {
  const a = await diag(app);
  await app.invoke("transport", { command: { kind: "play" } });
  await sleep(ms);
  await app.invoke("transport", { command: { kind: "pause" } });
  const b = await diag(app);
  return { presented: b.presented - a.presented, dropped: b.dropped - a.dropped };
}

/** axe-core's color-contrast rule over `selector` in the app's own web view. */
async function axeContrast(app, selector) {
  const AXE = path.join(path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1")), "..", "node_modules", "axe-core", "axe.min.js");
  if (!(await app.driver.executeScript("return !!window.axe;"))) await app.driver.executeScript(fs.readFileSync(AXE, "utf8"));
  return app.driver.executeAsyncScript(
    `const cb = arguments[arguments.length - 1];
     window.axe.run(document.querySelectorAll(arguments[0]), { runOnly: { type: "rule", values: ["color-contrast"] } })
       .then((r) => cb({ violations: r.violations.flatMap((v) => v.nodes.map((n) => n.target.join(" ") + ": " + n.failureSummary)),
                         passes: r.passes.reduce((s, v) => s + v.nodes.length, 0) }))
       .catch((e) => cb({ error: String(e) }));`,
    selector,
  );
}

/** A 10 s 3840x2160 30 fps H.264 test clip (made once per run with the fixture FFmpeg). */
function clip4k(ctx) {
  const out = path.join(ctx.work, "uhd-10s.mp4");
  if (fs.existsSync(out)) return out;
  const ff = process.env.OVE_FIXTURE_FFMPEG ?? "ffmpeg";
  const r = spawnSync(
    ff,
    ["-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=3840x2160:r=30:d=10", "-f", "lavfi", "-i",
      "sine=frequency=440:sample_rate=48000:duration=10", "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt",
      "yuv420p", "-c:a", "aac", "-shortest", out],
    { encoding: "utf8", timeout: 300000 },
  );
  assert.equal(r.status, 0, `the 4K clip could not be made: ${r.stderr}`);
  return out;
}

export const WORKSPACE_FLOWS = [
  {
    name: "workspace: layouts, a splitter drag while playing (frame drops measured), maximise, light theme passes axe",
    async run(ctx) {
      const { app, media } = ctx;
      await newProject(app, "Workspace E2E");
      await importFile(ctx, media.video);
      // 1.2: a splitter drag while the timeline plays. The viewer rectangle follows once per animation frame and the
      // stream backend keeps the last frame during the drag.
      const splitter = await app.find("splitter-panel");
      const before = await diag(app);
      await app.invoke("transport", { command: { kind: "play" } });
      const t0 = Date.now();
      for (const dx of [120, -160, 200, -160]) await app.drag(splitter, dx, 0);
      const dragMs = Date.now() - t0;
      await app.invoke("transport", { command: { kind: "pause" } });
      const after = await diag(app);
      const drag = { ms: dragMs, presented: after.presented - before.presented, dropped: after.dropped - before.dropped };
      ctx.log(`    splitter drag while playing: ${JSON.stringify(drag)}`);
      ctx.measure?.("splitterDrag", drag);
      const sizes = (await app.invoke("preferences_get")).preferences.layout.sizes;
      assert.ok(sizes.edit?.panel > 0, `the dragged size is stored (${JSON.stringify(sizes)})`);

      // Presets and maximise.
      await app.click("layout-menu-button");
      await app.click("layout-menu-item-review");
      await app.waitFor(async () => (await (await app.find("editor")).getAttribute("data-preset")) === "review", "Review layout");
      await app.click("timeline");
      await app.keys("`");
      await app.waitFor(async () => (await (await app.find("editor")).getAttribute("data-maximised")) === "timeline", "timeline maximised");
      await app.keys("`");
      await app.waitFor(async () => (await (await app.find("editor")).getAttribute("data-maximised")) === "", "restored");
      await app.click("layout-menu-button");
      await app.click("layout-menu-item-edit");

      // 7.1: both themes pass axe's contrast rule over the panels, the transport and the project bar.
      const regions = ".side-panel, .transport, .project-bar, .rail";
      const results = {};
      for (const theme of ["dark", "light"]) {
        await app.invoke("preferences_update", { patch: { theme } });
        await app.waitFor(
          async () => (await app.driver.executeScript("return document.documentElement.dataset.theme;")) === theme,
          `${theme} theme applied`,
        );
        await sleep(300);
        const r = await axeContrast(app, regions);
        assert.ok(!r.error, r.error);
        results[theme] = r;
        ctx.log(`    axe colour contrast, ${theme}: ${r.passes} passed, ${r.violations.length} violations`);
        for (const v of r.violations) ctx.log(`      ${v.replace(/\s+/g, " ")}`);
        captureScreen(path.join(ctx.out, `workspace-${theme}.png`));
      }
      await app.invoke("preferences_update", { patch: { theme: "dark" } });
      assert.deepEqual(results.light.violations, [], "light theme contrast");
      assert.deepEqual(results.dark.violations, [], "dark theme contrast");
    },
  },
  {
    name: "full screen: 4K media at 1x and 1.5x, frame drops measured",
    async run(ctx) {
      const { app } = ctx;
      const uhd = clip4k(ctx);
      await newProject(app, "Full screen 4K");
      await importFile(ctx, uhd);
      await app.keys("f");
      await app.waitFor(async () => (await (await app.find("viewer-area")).getAttribute("data-full")) === "true", "full screen");
      await sleep(1000);
      const rows = {};
      for (const rate of [1, 1.5]) {
        await app.invoke("transport", { command: { kind: "seekFrame", frame: 0 } });
        await app.invoke("transport", { command: { kind: "setRate", rate } });
        await sleep(500);
        rows[rate] = await playFor(app, 6000);
        ctx.log(`    4K full screen at ${rate}x for 6 s: ${JSON.stringify(rows[rate])}`);
      }
      ctx.measure?.("fullscreen4k", rows);
      captureScreen(path.join(ctx.out, "fullscreen-4k.png"));
      await app.invoke("transport", { command: { kind: "setRate", rate: 1 } });
      await app.keys(Key.ESCAPE);
      await app.waitFor(async () => (await (await app.find("viewer-area")).getAttribute("data-full")) === "false", "back");
      assert.ok(rows[1].presented > 0 && rows[1.5].presented > 0, "frames were presented at both rates");
    },
  },
  {
    name: "feedback: a window screenshot is taken without a permission prompt, blurred by default, and saved locally",
    async run(ctx) {
      const { app, media } = ctx;
      await newProject(app, "Feedback shot");
      await importFile(ctx, media.video);
      const save = async (blur) => {
        await app.click("help");
        await app.click("help-send-feedback");
        await app.find("feedback-dialog");
        await app.click("feedback-shot-toggle");
        const img = await app.find("feedback-shot-preview", 30000);
        assert.match(await img.getAttribute("src"), /^data:image\/png;base64,/);
        if (!blur) {
          await app.click("feedback-shot-blur");
          await sleep(500);
        }
        await app.click("feedback-save");
        const saved = await app.find("feedback-saved");
        const dir = /in (.+)\.\s/.exec(await app.textOf(saved))?.[1];
        assert.ok(dir && fs.existsSync(path.join(dir, "screenshot.png")), `screenshot saved in ${dir}`);
        assert.ok(fs.existsSync(path.join(dir, "report.txt")));
        await app.driver.executeScript(`document.querySelector('[data-testid="feedback-dialog"] button[aria-label="Close"]')?.click();`);
        await app.waitGone("feedback-dialog");
        return path.join(dir, "screenshot.png");
      };
      const blurred = await save(true);
      const sharp = await save(false);
      fs.copyFileSync(blurred, path.join(ctx.out, "feedback-blurred.png"));
      fs.copyFileSync(sharp, path.join(ctx.out, "feedback-sharp.png"));
      // The video frame's region in the screenshot (window pixels; the screenshot may be scaled from CSS pixels).
      const [vx, vy, vw, vh, cssWidth] = await app.driver.executeScript(
        `const r = (document.querySelector('[data-testid="viewer-rect"]') ?? document.querySelector('[data-testid="viewer-area"]')).getBoundingClientRect();
         return [r.x, r.y, r.width, r.height, window.innerWidth];`,
      );
      const k = pngSize(sharp)[0] / cssWidth;
      const region = [vx * k, vy * k, vw * k, vh * k];
      const [b, s] = [edgeEnergy(blurred, region), edgeEnergy(sharp, region)];
      ctx.log(`    viewer detail (mean edge map): blurred ${b.toFixed(2)}, sharp ${s.toFixed(2)}`);
      // The default really blurs the picture: fewer edges in the viewer than in the sharp screenshot.
      assert.ok(b < s, `the default screenshot has the video frame blurred (detail ${b} against ${s})`);
    },
  },
  {
    name: "background: the window closes, an MCP agent opens and edits the project, the tray shows it, pause, reopen, quit",
    async run(ctx) {
      const { app, media } = ctx;
      await newProject(app, "Background E2E");
      await importFile(ctx, media.video);
      // Off by default; the person turns it on in Settings > General.
      assert.equal((await app.invoke("preferences_get")).preferences.backgroundMode, false, "background mode is off by default");
      await app.click("go-home");
      await app.click("nav-settings");
      await app.click("set-general");
      await app.click("background-toggle");
      await app.waitFor(async () => (await app.invoke("preferences_get")).preferences.backgroundMode, "background mode on");

      // Close the window: the app keeps running, with its control link.
      assert.ok(closeAppWindow(ctx.appPath, "OpenVideoEditor"), "the window was asked to close");
      // The web view is gone with the window; the WebDriver session is dropped without quitting it (quitting ends the
      // process the driver started, which is the app that must keep running).
      ctx.app.driver = null;
      await sleep(3000);
      assert.ok(appRunning(ctx.appPath), "the app keeps running with no window");
      const c1 = JSON.parse(ove(ctx, "app", "context", "--json").stdout);
      assert.equal(c1.window, false, "no window");
      assert.equal(c1.backgroundMode, true);
      let tray = await control(ctx, "debug.tray", { id: "state" });
      ctx.log(`    tray: ${JSON.stringify(tray.menu)}`);
      assert.ok(tray.tray, "a tray icon is shown");
      for (const entry of ["Open OpenVideoEditor", "Recent projects", "Pause agent access", "Quit"])
        assert.ok(tray.menu.some((m) => m.startsWith(entry)), `${entry} in the tray menu`);
      const cfg = path.join(ctx.env.OVE_CONFIG_DIR);
      const prefs = JSON.parse(fs.readFileSync(path.join(cfg, "preferences.json"), "utf8"));
      assert.equal(prefs.backgroundNoticeShown, true, "the first close sent the one-time notice");

      // An MCP agent opens the project with no window and edits it.
      const agent = mcp(ctx);
      try {
        await agent.init();
        const opened = await agent.call("open_in_app", { project: "Background E2E", background: true });
        assert.ok(!opened.isError, JSON.stringify(opened));
        const rev0 = JSON.parse(ove(ctx, "app", "context", "--json").stdout).project.rev;
        const added = await agent.call("add_marker", { project: "Background E2E", at: 1, name: "from the agent" });
        assert.ok(!added.isError, JSON.stringify(added));
        const c2 = JSON.parse(ove(ctx, "app", "context", "--json").stdout);
        assert.ok(c2.project.rev > rev0, "the edit is a revision of the app's session");
        tray = await control(ctx, "debug.tray", { id: "state" });
        assert.equal(tray.agentProject, "Background E2E", "the tray names the project an agent is editing");
        assert.ok(tray.menu.some((m) => m.includes("An agent is editing Background E2E")), JSON.stringify(tray.menu));

        // Pause agent access from the tray: the next edit is refused and nothing changes.
        tray = await control(ctx, "debug.tray", { id: "tray.pause" });
        assert.equal(tray.paused, true);
        const refused = await agent.call("add_marker", { project: "Background E2E", at: 2, name: "refused" });
        assert.ok(refused.isError && JSON.stringify(refused).includes("agent.paused"), JSON.stringify(refused));
        assert.equal(JSON.parse(ove(ctx, "app", "context", "--json").stdout).project.rev, c2.project.rev, "unchanged");
        await control(ctx, "debug.tray", { id: "tray.pause" });
      } finally {
        agent.close();
      }

      // Open from the tray: a new window shows the project (its timeline is loaded into the viewer).
      await control(ctx, "debug.tray", { id: "tray.open" });
      const deadline = Date.now() + 60000;
      let c3;
      while (Date.now() < deadline) {
        c3 = JSON.parse(ove(ctx, "app", "context", "--json").stdout);
        if (c3.window && c3.playback?.hasMedia) break;
        await sleep(500);
      }
      ctx.log(`    reopened: window ${c3.window}, project ${c3.project?.name}, timeline loaded ${c3.playback?.hasMedia}`);
      await sleep(2000);
      captureScreen(path.join(ctx.out, "background-reopened.png"));
      assert.ok(c3.window && c3.playback?.hasMedia, "the reopened window shows the project");
      const history = JSON.parse(ove(ctx, "history", "Background E2E", "--json").stdout || "null");
      ctx.log(`    history entries: ${Array.isArray(history?.entries) ? history.entries.length : JSON.stringify(history)?.slice(0, 120)}`);

      // Quit from the tray: the app saves and exits; `ove app` then says it is not running (exit code 3).
      await control(ctx, "debug.tray", { id: "tray.quit" }).catch(() => {});
      const quitBy = Date.now() + 20000;
      while (appRunning(ctx.appPath) && Date.now() < quitBy) await sleep(200);
      assert.ok(!appRunning(ctx.appPath), "the app quit from the tray");
      assert.equal(ove(ctx, "app", "context").status, 3, "app commands report the app is not running");

      // Background mode off again for the flows after this one.
      const p = JSON.parse(fs.readFileSync(path.join(cfg, "preferences.json"), "utf8"));
      p.backgroundMode = false;
      fs.writeFileSync(path.join(cfg, "preferences.json"), JSON.stringify(p));
      await ctx.relaunch();
    },
  },
  {
    name: "first run to first export: the welcome, one clip, one export, timed",
    async run(ctx) {
      // Timed from launch. Windows keeps the profile (the welcome is reopened from Help when it is not new).
      await ctx.restartTimed?.();
      const t0 = ctx.launchedAt ?? Date.now();
      const { app, media } = ctx;
      if (await app.exists("welcome")) {
        ctx.log("    clean profile: the welcome is shown");
      } else {
        await app.click("help");
        await app.click("help-welcome");
      }
      await app.find("welcome");
      while (await app.exists("welcome-next")) await app.click("welcome-next");
      if (await app.exists("welcome-done")) await app.click("welcome-done");
      else if (await app.exists("welcome-skip")) await app.click("welcome-skip");
      await app.waitGone("welcome");
      await newProject(app, "First export");
      await importFile(ctx, media.video);
      await app.click("open-export");
      await app.find("export-presets", 30000);
      await app.click("export-start");
      await app.find("export-done", 10 * 60 * 1000);
      const seconds = (Date.now() - t0) / 1000;
      ctx.log(`    first run to first export: ${seconds.toFixed(1)} s`);
      ctx.measure?.("firstRunToExportSeconds", seconds);
      await app.clickText("Done", "export-dialog");
    },
  },
  {
    // 8.4a (Windows): the first launch of a run with a clean profile (run it alone, as the first flow, with a fresh
    // OVE_CONFIG_DIR, library and WEBVIEW2_USER_DATA_FOLDER): timed from the launch to the finished first export.
    // Release builds show the real file dialogs, so there the import and the export go to the commands the dialogs'
    // answers go to.
    name: "clean first run: the welcome on a clean profile, one clip, one export, timed from launch",
    firstRun: true,
    timeoutMs: 15 * 60 * 1000,
    async run(ctx) {
      const t0 = ctx.launchedAt ?? Date.now();
      const { app, media } = ctx;
      const release = /[\\/]release[\\/]/i.test(ctx.appPath);
      const marks = {};
      const mark = (what) => (marks[what] = Number(((Date.now() - t0) / 1000).toFixed(2)));
      if (!(await app.exists("welcome"))) {
        // Not the run's first launch (a full suite): there is no clean profile to time here.
        ctx.log("    skipped: not the first launch of a clean profile (run it alone: --only \"clean first run\")");
        return;
      }
      mark("welcome");
      let screens = 0;
      while (await app.exists("welcome-next")) {
        await app.click("welcome-next");
        screens++;
      }
      if (await app.exists("welcome-done")) await app.click("welcome-done");
      else if (await app.exists("welcome-skip")) await app.click("welcome-skip");
      await app.waitGone("welcome");
      mark("welcomeDone");
      await newProject(app, "First export");
      mark("project");
      if (release) {
        await app.invoke("import_media", { paths: [media.video] });
        await app.waitFor(async () => (await app.count("clip")) > 0, "the clip on the timeline", 120000);
      } else await importFile(ctx, media.video);
      mark("imported");
      await app.click("open-export");
      await app.find("export-presets", 30000);
      mark("exportDialog");
      if (release) {
        const opts = await app.invoke("export_options");
        const preset = opts.presets[0];
        const job = await app.invoke("queue_export", { form: preset.form, path: path.join(ctx.out, "first-export.mp4") });
        await app.waitFor(
          async () => {
            const j = (await app.invoke("export_jobs")).find((x) => x.id === job.id);
            if (j?.status === "failed") throw new Error(`export failed: ${j.error}`);
            return j?.status === "done";
          },
          "the first export to finish",
          10 * 60 * 1000,
          100,
        );
        ctx.log(`    preset: ${preset.name}`);
      } else {
        await app.click("export-start");
        await app.find("export-done", 10 * 60 * 1000);
      }
      const seconds = (Date.now() - t0) / 1000;
      mark("exported");
      ctx.log(`    clean first run to first export: ${seconds.toFixed(1)} s (${release ? "release" : "debug"} build, ${screens} welcome screens); marks ${JSON.stringify(marks)}`);
      ctx.measure("cleanFirstRunToExportSeconds", { seconds, release, screens, marks });
      if (!release) await app.clickText("Done", "export-dialog");
    },
  },
];
