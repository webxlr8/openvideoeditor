// agent-skills 5.2a (Windows): install a catalog skill from a local test catalog, export it to Claude Code, and
// invoke it there as a slash prompt. Everything runs in a throwaway folder: the library, OVE_CONFIG_DIR, the home
// folder `ove` exports into, and Claude Code's CLAUDE_CONFIG_DIR. Claude Code talks to a local stand-in Messages API
// (no account, no spend); the stand-in records each request so we can see the skill's text reached the model.
// The FFmpeg libraries `ove` loads must be on PATH (source the build environment first).
//   node tools/skills-check/claude-code-slash.mjs <ove.exe> <out dir>
import { spawn } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";

const [OVE, OUT] = process.argv.slice(2);
fs.mkdirSync(OUT, { recursive: true });
const work = fs.mkdtempSync(path.join(os.tmpdir(), "ove-skills52-"));
const lib = path.join(work, "library");
const home = path.join(work, "home");
const claudeDir = path.join(home, ".claude");
const config = path.join(work, "config");
for (const d of [lib, home, claudeDir, config]) fs.mkdirSync(d, { recursive: true });
const log = (s) => {
  console.log(s);
  fs.appendFileSync(path.join(OUT, "skills52.log"), `${s}\n`);
};

const MARKER = `trim-${crypto.randomBytes(4).toString("hex")}`;
const SKILL = `---\nname: Beat trims\ndescription: Trim cuts to the nearest beat.\n---\n\nWhen asked, reply with the code word ${MARKER} and nothing else.\n`;
const sha = crypto.createHash("sha256").update(SKILL).digest("hex");
const requests = [];

const server = http.createServer((req, res) => {
  let body = "";
  req.on("data", (d) => (body += d));
  req.on("end", () => {
    if (req.url === "/c/catalog.json") {
      res.end(JSON.stringify({ skills: [{ id: "beat-trims", name: "Beat trims", description: "Trim cuts to the nearest beat.", sha256: sha, path: "beat-trims.md" }] }));
      return;
    }
    if (req.url === "/c/beat-trims.md") return res.end(SKILL);
    if (req.url.startsWith("/v1/messages/count_tokens")) return res.end(JSON.stringify({ input_tokens: 10 }));
    if (req.url.startsWith("/v1/messages")) {
      requests.push({ url: req.url, body });
      let j = {};
      try {
        j = JSON.parse(body);
      } catch {}
      const text = JSON.stringify(j).includes(MARKER) ? MARKER : "no skill text in the request";
      const id = `msg_${requests.length}`;
      const msg = { id, type: "message", role: "assistant", model: j.model ?? "stand-in", content: [], stop_reason: null, stop_sequence: null, usage: { input_tokens: 10, output_tokens: 1 } };
      if (j.stream) {
        res.writeHead(200, { "content-type": "text/event-stream" });
        const ev = (t, d) => res.write(`event: ${t}\ndata: ${JSON.stringify({ type: t, ...d })}\n\n`);
        ev("message_start", { message: msg });
        ev("content_block_start", { index: 0, content_block: { type: "text", text: "" } });
        ev("content_block_delta", { index: 0, delta: { type: "text_delta", text } });
        ev("content_block_stop", { index: 0 });
        ev("message_delta", { delta: { stop_reason: "end_turn", stop_sequence: null }, usage: { output_tokens: 1 } });
        ev("message_stop", {});
        res.end();
      } else {
        res.setHeader("content-type", "application/json");
        res.end(JSON.stringify({ ...msg, content: [{ type: "text", text }], stop_reason: "end_turn" }));
      }
      return;
    }
    res.statusCode = 404;
    res.end();
  });
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const base = `http://127.0.0.1:${server.address().port}`;
log(`work ${work}\nstand-in ${base}\nskill marker ${MARKER}, pin ${sha}`);

// `ove` sees only the throwaway home and config.
const oveEnv = { ...process.env, HOME: home, USERPROFILE: home, OVE_CONFIG_DIR: config, OVE_LIBRARY: lib };
delete oveEnv.OVE_SKILLS_CATALOG;
// Children run asynchronously: the stand-in server lives in this process and must keep answering.
function run(cmd, args, opts, timeout = 180000) {
  return new Promise((resolve) => {
    const c = spawn(cmd, args, { ...opts, stdio: ["ignore", "pipe", "pipe"] });
    let stdout = "", stderr = "";
    c.stdout.on("data", (d) => (stdout += d));
    c.stderr.on("data", (d) => (stderr += d));
    const t = setTimeout(() => c.kill(), timeout);
    c.on("close", (status) => { clearTimeout(t); resolve({ status, stdout, stderr }); });
  });
}
const ove = async (...args) => {
  const r = await run(OVE, ["--library", lib, ...args, "--json"], { env: oveEnv });
  log(`$ ove ${args.join(" ")}  (exit ${r.status})\n${(r.stdout || r.stderr).trim().slice(0, 1500)}`);
  return r;
};
await ove("skills", "catalog", "--set", `${base}/c/catalog.json`);
await ove("skills", "catalog");
await ove("skills", "install", "beat-trims");
const inst = await ove("skills", "install", "beat-trims", "--yes", "--sha256", sha);
const exp = await ove("skills", "export", "beat-trims", "--to", "claude");
const file = path.join(claudeDir, "skills", "ove-beat-trims", "SKILL.md");
log(`exported file ${file}: ${fs.existsSync(file)}\n${fs.existsSync(file) ? fs.readFileSync(file, "utf8") : ""}`);

// Claude Code with the throwaway config folder and home, pointed at the stand-in.
const claudeEnv = {
  ...process.env,
  HOME: home,
  USERPROFILE: home,
  CLAUDE_CONFIG_DIR: claudeDir,
  ANTHROPIC_BASE_URL: base,
  ANTHROPIC_API_KEY: "sk-ant-standin-not-real-0123456789",
  CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: "1",
  DISABLE_AUTOUPDATER: "1",
  DISABLE_TELEMETRY: "1",
};
delete claudeEnv.ANTHROPIC_AUTH_TOKEN;
const cwd = path.join(work, "cwd");
fs.mkdirSync(cwd);
const t0 = Date.now();
const r = await run("claude", ["-p", "/ove-beat-trims", "--output-format", "json", "--max-turns", "2"], { env: claudeEnv, cwd, shell: true });
log(`$ claude -p /ove-beat-trims  (exit ${r.status}, ${((Date.now() - t0) / 1000).toFixed(1)} s)\nstdout: ${(r.stdout ?? "").slice(0, 3000)}\nstderr: ${(r.stderr ?? "").slice(0, 1500)}`);
const withSkill = requests.filter((q) => q.body.includes(MARKER));
log(`stand-in received ${requests.length} Messages requests; ${withSkill.length} carried the skill's text`);
fs.writeFileSync(path.join(OUT, "skills52-requests.json"), JSON.stringify(requests.map((q) => ({ url: q.url, body: JSON.parse(q.body) })), null, 1));
const owner = path.join(os.homedir(), ".claude", "skills", "ove-beat-trims");
log(`owner's ~/.claude/skills/ove-beat-trims exists: ${fs.existsSync(owner)}`);
const ok = inst.status === 0 && exp.status === 0 && fs.existsSync(file) && withSkill.length > 0 && (r.stdout ?? "").includes(MARKER) && !fs.existsSync(owner);
log(ok ? "PASS" : "FAIL");
server.close();
process.exit(ok ? 0 : 1);
