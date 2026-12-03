// Built-app check of two Settings actions the flow suite cannot run (add-settings-and-templates 1.3 and 1.4, Windows):
//
// - Settings → Library: choose another library folder (the flow suite sets OVE_LIBRARY, which locks the choice), a
//   new project lands there, then back to the default. The choice is kept in a temporary OVE_SETTINGS_DIR.
// - Settings → Agents & command line: "Add to PATH" puts the app's folder on the user's Path (HKCU, no
//   administrator); a new process reads it from the registry; "Remove from PATH" takes it out. The user's Path is
//   read first and written back if anything differs at the end.
//
//   node e2e-app/settings-check.mjs            (the debug app at target/debug, as run.mjs finds it)
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { AppSession } from "./lib/session.mjs";
import { WINDOWS, freePort, sleep, startTauriDriver, stop, which } from "./lib/support.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const repo = path.resolve(here, "../../..");
const exe = (n) => (WINDOWS ? `${n}.exe` : n);
const targetDir = process.env.CARGO_TARGET_DIR ? path.resolve(process.env.CARGO_TARGET_DIR) : path.join(repo, "target");
const APP = path.resolve(process.env.OVE_E2E_APP ?? path.join(targetDir, "debug", exe("ove-desktop")));
const TAURI_DRIVER =
  process.env.OVE_E2E_TAURI_DRIVER ?? which("tauri-driver") ?? path.join(os.homedir(), ".cargo", "bin", exe("tauri-driver"));

const work = fs.mkdtempSync(path.join(os.tmpdir(), "ove-settings-check-"));
const dialogs = path.join(work, "dialogs");
const chosen = path.join(work, "Chosen Library");
fs.mkdirSync(dialogs, { recursive: true });
fs.mkdirSync(chosen, { recursive: true });
const env = { ...process.env, OVE_SETTINGS_DIR: path.join(work, "settings"), OVE_CONFIG_DIR: path.join(work, "config"), OVE_E2E_DIALOGS: dialogs };
delete env.OVE_LIBRARY;
const log = (s) => console.log(s);

/** The user's Path value as a new process would read it (HKCU\Environment). */
/** The user's Path value as stored: its type and its text, unexpanded (`%USERPROFILE%` stays as written). */
const userPath = () =>
  execFileSync(
    "powershell",
    [
      "-NoProfile",
      "-Command",
      "$k = Get-Item 'HKCU:\\Environment'; $k.GetValueKind('Path').ToString() + '|' + $k.GetValue('Path', $null, 'DoNotExpandEnvironmentNames')",
    ],
    { encoding: "utf8" },
  ).replace(/\r?\n$/, "");
/** Writes a value read by `userPath` back with its type. */
const setUserPath = (v) =>
  execFileSync(
    "powershell",
    [
      "-NoProfile",
      "-Command",
      "$kind, $text = $env:OVE_RESTORE -split '\\|', 2; Set-ItemProperty -Path 'HKCU:\\Environment' -Name Path -Value $text -Type $kind",
    ],
    { env: { ...process.env, OVE_RESTORE: v } },
  );

const port = await freePort();
const driver = await startTauriDriver({ bin: TAURI_DRIVER, nativeDriver: process.env.OVE_E2E_NATIVE_DRIVER, port, env, logFile: path.join(work, "tauri-driver.log") });
const app = await new AppSession({ server: `http://127.0.0.1:${port}/`, application: APP, log }).start();
const original = WINDOWS ? userPath() : null;
let failed = null;
try {
  await app.click("nav-settings");
  await app.find("settings");

  // 1.3: another library folder.
  await app.click("set-library");
  const before = await app.text("library-dir");
  log(`  library now: ${before}`);
  fs.writeFileSync(path.join(dialogs, "open.txt"), chosen);
  await app.click("library-choose");
  await app.waitFor(async () => (await app.text("library-dir")) === chosen, "the chosen library");
  log(`  chose: ${await app.text("library-dir")}; note: ${await app.text("library-note")}`);
  const setting = JSON.parse(fs.readFileSync(path.join(env.OVE_SETTINGS_DIR, fs.readdirSync(env.OVE_SETTINGS_DIR)[0]), "utf8"));
  assert.equal(setting.library, chosen, "the choice is kept for the app and the command line");
  // A new project goes to the chosen library.
  await app.click("nav-home");
  await app.click("home-blank");
  await app.find("editor");
  const bundle = (await app.project()).bundle;
  assert.ok(path.resolve(bundle).startsWith(path.resolve(chosen)), `${bundle} is in ${chosen}`);
  log(`  new project: ${bundle}`);
  await app.click("go-home");
  await app.find("home");
  await app.click("nav-settings");
  await app.click("set-library");
  await app.click("library-default");
  await app.waitFor(async () => (await app.text("library-dir")) === before, "back to the default library");
  log("  back to the default library");

  // 1.4: the command line on the user's Path (Windows).
  if (WINDOWS) {
    await app.click("set-agents");
    await app.find("cli-row");
    const row = async () => app.text("cli-row");
    log(`  ${await row()}`);
    const appDir = path.dirname(APP).toLowerCase();
    const has = () => userPath().toLowerCase().split(";").some((e) => e.replace(/[\\/]+$/, "") === appDir);
    const wasOn = has();
    await app.click("cli-install");
    await app.waitFor(async () => has() !== wasOn, "the user Path to change");
    log(`  ${wasOn ? "removed from" : "added to"} the user Path: ${await row()}`);
    if (!wasOn) {
      // A new process (as a new terminal would) finds ove.
      const found = execFileSync("powershell", ["-NoProfile", "-Command",
        "$env:Path = [Environment]::GetEnvironmentVariable('Path','User') + ';' + [Environment]::GetEnvironmentVariable('Path','Machine'); (Get-Command ove -ErrorAction Stop).Source"],
        { encoding: "utf8" }).trim();
      log(`  a new terminal finds: ${found}`);
      assert.equal(path.dirname(found).toLowerCase(), appDir);
    }
    await app.click("cli-install");
    await app.waitFor(async () => has() === wasOn, "the user Path back as it was");
    assert.equal(userPath(), original, "the user Path is exactly as before");
    log("  the user Path is as before");
  }
} catch (e) {
  failed = e;
} finally {
  if (WINDOWS && original !== null && userPath() !== original) {
    setUserPath(original);
    log("  (the user Path was restored)");
  }
  await app.quit();
  stop(driver);
  await sleep(500);
}
if (failed) {
  console.error(failed);
  process.exit(1);
}
log("settings check passed");
