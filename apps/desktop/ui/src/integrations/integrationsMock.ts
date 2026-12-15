// The browser stand-in for the integration commands (Settings → Integrations): a registry a test can fill, change,
// revoke from or take offline, the installed integrations, the keychain (only whether each secret is set), and the
// agents the tools can be given to. Hashes are a stand-in, not SHA-256. `fetches` counts registry requests.
import type {
  AgentRow,
  AppError,
  DetailsView_Serialize,
  EntryRow_Serialize,
  InstalledRow_Serialize,
  IntegrationsView_Serialize,
  RegistryView_Serialize,
  RemoveOutcome,
} from "../bindings";
import { hash } from "../skills/skillsMock";

type Ok<T> = { status: "ok"; data: T };
type Err = { status: "error"; error: AppError };
type Res<T> = Promise<Ok<T> | Err>;

export const MOCK_DEFAULT_REGISTRY =
  "https://raw.githubusercontent.com/webxlr8/openvideoeditor-integrations/main/index/v1.json";

/** A registry entry (its manifest, as far as the UI sees it). */
export type MockIntegrationEntry = {
  id: string;
  name: string;
  version: string;
  description: string;
  publisher: string;
  publisherUrl?: string | null;
  homepage: string;
  licence: string;
  reviewed: boolean;
  skills: string[];
  tools: string[];
  asksAlways: string[];
  network: string[];
  /** `none`, `own` or `any`. */
  files: string;
  secrets: { env: string; label: string; url: string }[];
  /** How its tool server runs; null: skills only. */
  server: "node" | "download" | null;
  /** A download server with nothing for this computer. */
  noDownload?: boolean;
};

export type MockInstalledIntegration = {
  manifest: MockIntegrationEntry;
  sha256: string;
  enabled: boolean;
  dontAsk: boolean;
  revoked: string | null;
  hasServer: boolean;
  connected: string[];
  /** Skills the person edited (kept on remove). */
  editedSkills: string[];
};

export type MockIntegrations = {
  /** What the person set; empty: the public registry. */
  registrySetting: string;
  registry: MockIntegrationEntry[];
  /** Set: the registry cannot be reached, with this reason. */
  offline: string | null;
  legacy: boolean;
  skipped: string[];
  /** The registry's revoked list: id → reason. */
  revoked: Record<string, string>;
  installed: MockInstalledIntegration[];
  nodeFound: boolean;
  agents: AgentRow[];
  /** Secrets in the keychain, as `<id>:<env>` (never their values). */
  secrets: string[];
  /** Agents removing could not take the tools out of: `<agent>: <reason>`. */
  notDisconnected: string[];
  /** Registry requests made. */
  fetches: number;
};

export function manifestHash(m: MockIntegrationEntry): string {
  return hash(JSON.stringify(m));
}

/** A reviewed skills-and-tools entry; tests override what they need. */
export function mockEntry(over: Partial<MockIntegrationEntry> & { id: string }): MockIntegrationEntry {
  return {
    name: over.id,
    version: "1.0.0",
    description: `What ${over.id} does.`,
    publisher: "Example Publisher",
    publisherUrl: null,
    homepage: `https://example.com/${over.id}`,
    licence: "MIT",
    reviewed: true,
    skills: [],
    tools: [],
    asksAlways: [],
    network: [],
    files: "none",
    secrets: [],
    server: null,
    ...over,
  };
}

/** Installs `m` as the mock's ledger would after a verified install. */
export function mockInstalled(
  m: MockIntegrationEntry,
  over: Partial<Omit<MockInstalledIntegration, "manifest">> = {},
): MockInstalledIntegration {
  return {
    manifest: m,
    sha256: manifestHash(m),
    enabled: true,
    dontAsk: false,
    revoked: null,
    hasServer: m.server !== null,
    connected: [],
    editedSkills: [],
    ...over,
  };
}

export function initialIntegrations(): MockIntegrations {
  return {
    registrySetting: "",
    registry: [],
    offline: null,
    legacy: false,
    skipped: [],
    revoked: {},
    installed: [],
    nodeFound: true,
    agents: [
      { id: "claude", name: "Claude Code", available: true },
      { id: "codex", name: "Codex", available: false },
      { id: "cursor", name: "Cursor", available: false },
    ],
    secrets: [],
    notDisconnected: [],
    fetches: 0,
  };
}

const kind = (m: MockIntegrationEntry) =>
  m.server === null ? "skills" : m.skills.length > 0 ? "skillsAndTools" : "tools";

export function createIntegrationsMock(
  s: () => MockIntegrations,
  ok: <T>(d: T) => Promise<Ok<T>>,
  fail: (code: Err["error"]["code"], message: string) => Promise<Err>,
  track: (name: string) => void,
) {
  const find = (id: string) => s().installed.find((i) => i.manifest.id === id);
  const entry = (id: string) => s().registry.find((e) => e.id === id);
  const installedRow = (i: MockInstalledIntegration): InstalledRow_Serialize => ({
    id: i.manifest.id,
    name: i.manifest.name,
    version: i.manifest.version,
    description: i.manifest.description,
    publisher: i.manifest.publisher,
    reviewed: i.manifest.reviewed,
    enabled: i.enabled,
    dontAsk: i.dontAsk,
    revoked: i.revoked,
    hasServer: i.hasServer,
    skills: i.manifest.skills,
    tools: i.manifest.tools,
    asksAlways: i.manifest.asksAlways,
    connected: i.connected,
    registry: s().registrySetting || MOCK_DEFAULT_REGISTRY,
  });
  const entryRow = (m: MockIntegrationEntry): EntryRow_Serialize => {
    const i = find(m.id);
    return {
      id: m.id,
      name: m.name,
      version: m.version,
      description: m.description,
      publisher: m.publisher,
      publisherUrl: m.publisherUrl ?? null,
      homepage: m.homepage,
      licence: m.licence,
      reviewed: m.reviewed,
      kind: kind(m),
      manifestSha256: manifestHash(m),
      installedVersion: i ? i.manifest.version : null,
      updateAvailable: !!i && i.sha256 !== manifestHash(m),
    };
  };
  const unavailable = (m: MockIntegrationEntry): string | null => {
    if (m.server === "node" && !s().nodeFound)
      return "this integration's tools need Node.js, which is not installed (nodejs.org)";
    if (m.server === "download" && m.noDownload) return "this integration's tools are not offered for macos-aarch64";
    return null;
  };
  const reach = (): Err | null =>
    s().offline ? { status: "error", error: { code: "io", message: s().offline! } } : null;
  return {
    integrationsView: (): Res<IntegrationsView_Serialize> =>
      ok({
        registryUrl: s().registrySetting || MOCK_DEFAULT_REGISTRY,
        registrySetting: s().registrySetting,
        defaultRegistry: MOCK_DEFAULT_REGISTRY,
        installed: s().installed.map(installedRow),
        nodeFound: s().nodeFound,
        agents: s().agents,
      }),
    integrationsRegistry: (): Res<RegistryView_Serialize> => {
      s().fetches++;
      const down = reach();
      if (down) return Promise.resolve(down);
      const revokedNow: string[] = [];
      for (const i of s().installed) {
        const why = s().revoked[i.manifest.id];
        if (why && !i.revoked) {
          i.revoked = why;
          i.enabled = false;
          revokedNow.push(`${i.manifest.id}: ${why}`);
        }
      }
      const entries = [...s().registry].sort(
        (a, b) => Number(b.reviewed) - Number(a.reviewed) || a.id.localeCompare(b.id),
      );
      return ok({
        url: s().registrySetting || MOCK_DEFAULT_REGISTRY,
        entries: entries.map(entryRow),
        skipped: s().skipped,
        revokedNow,
        legacy: s().legacy,
      });
    },
    integrationDetails: (id: string): Res<DetailsView_Serialize> => {
      s().fetches++;
      const down = reach();
      if (down) return Promise.resolve(down);
      const m = entry(id);
      if (!m) return fail("not_found", `the registry has no integration \`${id}\``);
      const i = find(id);
      const sha = manifestHash(m);
      const set = (env: string) => !!i && s().secrets.includes(`${id}:${env}`);
      return ok({
        entry: entryRow(m),
        skills: m.skills,
        tools: m.tools,
        asksAlways: m.asksAlways,
        network: m.network,
        files: m.files,
        secrets: m.secrets.map((x) => ({ ...x, set: set(x.env) })),
        serverKind: m.server,
        serverUnavailable: unavailable(m),
        installed: i ? installedRow(i) : null,
        diff:
          i && i.sha256 !== sha
            ? {
                fromVersion: i.manifest.version,
                addedHosts: m.network.filter((h) => !i.manifest.network.includes(h)),
                removedHosts: i.manifest.network.filter((h) => !m.network.includes(h)),
                files: i.manifest.files !== m.files ? [i.manifest.files, m.files] : null,
                addedSecrets: m.secrets.map((x) => x.env).filter((e) => !i.manifest.secrets.some((x) => x.env === e)),
                addedTools: m.tools.filter((t) => !i.manifest.tools.includes(t)),
                removedTools: i.manifest.tools.filter((t) => !m.tools.includes(t)),
                serverChanged: i.manifest.server !== m.server,
              }
            : null,
      });
    },
    integrationInstall: (id: string, sha256: string, skillsOnly: boolean): Res<InstalledRow_Serialize> => {
      track(`integrationInstall:${id}:${sha256}:${skillsOnly}`);
      s().fetches++;
      const down = reach();
      if (down) return Promise.resolve(down);
      const m = entry(id);
      if (!m) return fail("not_found", `the registry has no integration \`${id}\``);
      if (manifestHash(m) !== sha256)
        return fail(
          "invalid_argument",
          `\`${id}\` changed in the registry since its details were shown; look at them again before installing`,
        );
      const why = unavailable(m);
      if (why && !skillsOnly) return fail("unsupported", why);
      const before = find(id);
      const next = mockInstalled(m, {
        hasServer: !skillsOnly && m.server !== null,
        enabled: before?.enabled ?? true,
        dontAsk: before?.dontAsk ?? false,
        connected: before?.connected ?? [],
      });
      s().installed = [...s().installed.filter((i) => i.manifest.id !== id), next];
      return ok(installedRow(next));
    },
    integrationRemove: (id: string): Res<RemoveOutcome> => {
      track(`integrationRemove:${id}`);
      const i = find(id);
      if (!i) return fail("not_found", `${id} is not installed.`);
      s().installed = s().installed.filter((x) => x !== i);
      s().secrets = s().secrets.filter((x) => !x.startsWith(`${id}:`));
      return ok({
        removedSkills: i.manifest.skills.filter((k) => !i.editedSkills.includes(k)),
        keptSkills: i.editedSkills,
        notDisconnected: s().notDisconnected.filter((x) => i.connected.includes(x.split(":")[0])),
      });
    },
    integrationSetEnabled: (id: string, on: boolean): Res<InstalledRow_Serialize> => {
      track(`integrationSetEnabled:${id}:${on}`);
      const i = find(id);
      if (!i) return fail("not_found", `${id} is not installed.`);
      if (on && i.revoked) return fail("invalid_argument", `${id} was revoked by the registry and stays off`);
      i.enabled = on;
      return ok(installedRow(i));
    },
    integrationSetDontAsk: (id: string, on: boolean): Res<InstalledRow_Serialize> => {
      track(`integrationSetDontAsk:${id}:${on}`);
      const i = find(id);
      if (!i) return fail("not_found", `${id} is not installed.`);
      if (on && !i.manifest.reviewed)
        return fail("invalid_argument", `"Don't ask" is only for reviewed integrations; ${id} is not reviewed`);
      i.dontAsk = on;
      return ok(installedRow(i));
    },
    integrationSetSecret: (id: string, env: string, value: string): Res<null> => {
      // The value is never recorded, only whether one was given.
      track(`integrationSetSecret:${id}:${env}:${value.trim() ? "set" : "clear"}`);
      const i = find(id);
      if (!i) return fail("not_found", `${id} is not installed.`);
      if (!i.manifest.secrets.some((x) => x.env === env))
        return fail("invalid_argument", `${id} declares no secret ${env}.`);
      const key = `${id}:${env}`;
      s().secrets = s().secrets.filter((x) => x !== key);
      if (value.trim()) s().secrets.push(key);
      return ok(null);
    },
    integrationConnect: (id: string, agent: string, on: boolean): Res<InstalledRow_Serialize> => {
      track(`integrationConnect:${id}:${agent}:${on}`);
      const i = find(id);
      if (!i) return fail("not_found", `${id} is not installed.`);
      if (on && (!i.enabled || i.revoked || !i.hasServer))
        return fail("invalid_argument", `${id} has no tool server that can run (off, revoked or skills only).`);
      i.connected = on ? [...new Set([...i.connected, agent])] : i.connected.filter((a) => a !== agent);
      return ok(installedRow(i));
    },
    integrationsSetRegistry: (url: string): Res<null> => {
      track(`integrationsSetRegistry:${url}`);
      const u = url.trim();
      if (u && !/^(https:\/\/|file:\/\/|http:\/\/(localhost|127\.0\.0\.1)[:/])/.test(u))
        return fail("invalid_argument", `"${u}" is not an HTTPS address (http only to this computer, or file://)`);
      s().registrySetting = u;
      return ok(null);
    },
  };
}
