// Screenshots of fixed app views, for "did this change move a pixel" checks (add-preferences-i18n-and-keymaps 7.1:
// the dark theme before and after the colour tokens). Not part of the flow suite.
//
//   node e2e-app/shots.mjs <out dir>            (the debug app at target/debug, as run.mjs finds it)
//
// Views: Home, Settings → Shortcuts, Settings → Privacy, the editor with the sample project, the clip menu and the
// shortcut list. Compare two runs with tools/ffmpeg or any image diff; the files are named after the view.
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
const out = path.resolve(process.argv[2] ?? path.join(here, "artefacts", "shots"));
fs.mkdirSync(out, { recursive: true });

const work = fs.mkdtempSync(path.join(os.tmpdir(), "ove-shots-"));
const env = {
  ...process.env,
  OVE_LIBRARY: path.join(work, "library"),
  OVE_CONFIG_DIR: path.join(work, "config"),
  OVE_E2E_DIALOGS: path.join(work, "dialogs"),
};
const log = (s) => console.log(s);
const port = await freePort();
const driver = await startTauriDriver({
  bin: TAURI_DRIVER,
  nativeDriver: process.env.OVE_E2E_NATIVE_DRIVER,
  port,
  env,
  logFile: path.join(out, "tauri-driver.log"),
});
const app = await new AppSession({ server: `http://127.0.0.1:${port}/`, application: APP, log }).start();
const shot = async (name) => {
  await sleep(600);
  const png = await app.driver.takeScreenshot();
  fs.writeFileSync(path.join(out, `${name}.png`), Buffer.from(png, "base64"));
  log(`  ${name}.png`);
};
try {
  // A fixed window size, so two runs compare pixel for pixel.
  await app.driver.manage().window().setRect({ width: 1440, height: 900 });
  await app.find("home");
  await shot("home");
  await app.click("nav-settings");
  await app.find("settings");
  await app.click("set-shortcuts");
  await shot("settings-shortcuts");
  await app.click("set-privacy");
  await shot("settings-privacy");
  await app.click("nav-home");
  await app.click("help");
  await app.click("help-sample");
  await app.find("editor");
  await app.waitFor(async () => (await app.count('[data-testid="clip"]')) > 0, "the sample's clips");
  await shot("editor");
  const clip = (await app.all('[data-testid="clip"]'))[0];
  await app.driver.actions({ async: true }).contextClick(clip).perform();
  await shot("editor-clip-menu");
  await app.keys(""); // Esc
  await app.keys("?");
  await app.find("shortcuts-overlay");
  await shot("shortcuts");
} finally {
  await app.quit();
  stop(driver);
}
