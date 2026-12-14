# Design: add-integrations-marketplace

## Context

See proposal.md (Why). What exists today:

- Skill store and catalog (`crates/ove-tools/src/skills/`): skills live in `<library>/.skills/<id>/SKILL.md` with a
  ledger of origin and SHA-256; `catalog.rs` fetches a JSON catalog (`{entries: [{id, name, description, sha256,
  path}]}`, at most 1 MB and 500 entries) over HTTPS, shows a preview, installs only when the hash matches what the
  person saw, and offers updates without overwriting edits. Address: Settings or `OVE_SKILLS_CATALOG`.
- In-app chat with an installed agent (`apps/desktop/src-tauri/src/local_agent.rs`, `crates/ove-agents/src/acp.rs`):
  `session/new` passes `mcpServers` (today only the session's own `ove mcp --project … --turn …`, named
  `ove-chat-<8 hex>`). Permission requests are granted only for that server's tools (`acp::Allow`); everything else is
  refused. The agent's process gets a `PATH` with the usual install folders, so `npx` starts (chat connectors already
  run from npm at pinned versions, `prepare_adapter`).
- Connect (`crates/ove-agents/src/clients.rs`, `lib.rs`): writes the editor's server into Claude Desktop, Cursor, Claude
  Code and Codex configurations, and removes only its own entry.
- Keys: the built-in assistant's and the generation providers' keys are in the OS keychain (`crates/ove-agent/src/
  keys.rs`, `crates/ove-generate/src/keys.rs`).

## Goals / Non-Goals

**Goals:**
- A stranger can publish an integration with a pull request and a person can install it in one step, without any code
  of the integration running inside the editor.
- Every byte installed is pinned by the registry and checked on this computer.
- The editor's own guarantees hold: chats edit only the open project through the editor's tools; integration tools are
  added next to them, attributed, and can be turned off.

**Non-Goals:**
- Sandboxing tool servers. They run with the person's rights, like any program the person installs; the app states
  this plainly and shows declared permissions, but cannot enforce them (D7).
- Serving the registry from our own server.

## Decisions

### D1. An integration is a manifest + skills + at most one tool server
`integration.json` (schema in the registry repository, `schema/integration.v1.json`):

```json
{
  "id": "music-library",
  "name": "Music Library",
  "version": "1.2.0",
  "description": "Search and license tracks from Example Music.",
  "publisher": { "name": "Example Music", "url": "https://example.com" },
  "licence": "MIT",
  "homepage": "https://github.com/example/ove-music",
  "skills": ["skills/scoring-a-cut/SKILL.md"],
  "server": {
    "npm": { "package": "@example/ove-music-mcp", "version": "1.2.0", "integrity": "sha512-…" },
    "args": [],
    "tools": ["search_tracks", "license_track"]
  },
  "permissions": { "network": ["api.example.com"], "files": "project" },
  "secrets": [{ "env": "EXAMPLE_MUSIC_KEY", "label": "API key", "url": "https://example.com/keys" }]
}
```

`server` is either `npm` (exact version and npm's `integrity`) or `download` (`{"macos-arm64": {url, sha256},
"windows-x64": {url, sha256}}` of a single executable or a `.tar.gz`/`.zip` with `bin`). `tools` lists the tool names
the server offers; the chat grants only those (D5). `files` is `none`, `project` (the open project's folder) or
`any`, declared for the person to read.

*Alternatives:* WebAssembly components (sandboxed, but no MCP ecosystem and a runtime to ship); Python/`uvx` (more
servers exist, but a second runtime to find and pin): later.

### D2. Registry = static files in the public repository; the index is the trust root
`webxlr8/openvideoeditor-integrations`:

```
integrations/<id>/integration.json
integrations/<id>/skills/<name>/SKILL.md
schema/integration.v1.json  schema/index.v1.json
template/                    (one skill + a TypeScript MCP server using the official SDK)
tools/check.mjs              (every check; runs in CI and locally)
tools/build-index.mjs
docs/building.md  CONTRIBUTING.md  LICENSE (MIT)
index/v1.json                (built by CI on main; not edited by hand)
```

CI on a pull request runs `check.mjs`: schema, id format and uniqueness, one integration per PR, exact versions, npm
integrity equals the npm registry's for that version, downloads reachable and their SHA-256 matching, SPDX licence on
the OSI list, secret scan (token patterns, high-entropy strings) over the changed files, skill frontmatter valid. On
merge to `main`, CI builds `index/v1.json`: `{format: 1, built: <commit>, integrations: [{manifest, manifestSha256,
skills: [{path, sha256}], reviewed}]}`. The app reads it from
`https://raw.githubusercontent.com/webxlr8/openvideoeditor-integrations/main/index/v1.json` (default address), at most
4 MB. `reviewed` is set from `reviewed.json`, which only maintainers change (CODEOWNERS); a manifest whose `server` or
`permissions` changed drops out of `reviewed.json` in the same CI run until re-reviewed.

The index is not signed in v1: trust is HTTPS to GitHub plus the repository's branch protection and review. Signing
(minisign over the index, key in the app) is a follow-up once the owner holds a release key (add-distribution).

*Alternatives:* a registry service (accounts, uploads, moderation tools) — out of scope; npm search by keyword — no
review, no pinning, and any package could claim to be an integration.

### D3. One store, two kinds of content
`<config>/integrations/<id>/` holds the installed `integration.json`, a ledger (version, hashes, installed at, on/off)
and the tool server (`server/`: an npm cache directory or the unpacked download). Skills go to the existing skill store
with origin `Integration { id, registry }`, so the existing list, read, export and update rules apply and the chat's
skill index includes them; an integration turned off hides its skills from the index (they stay on disk).

Install is all-or-nothing: download and verify into `<config>/integrations/.staging-<id>/`, then rename; skills are
written last, and a failure removes what was written (the skill store's `write` is per skill, so the installer keeps a
list and undoes it).

### D4. npm tool servers run through `npx` with the pinned version, prepared at install
Install runs `npx --yes --package <pkg>@<version> -- node -e ""` with `npm_config_cache=<config>/integrations/<id>/
server/npm` (the same preparation as `prepare_adapter`), then checks the package's `integrity` in the cache's
`_cacache` index against the manifest before marking it installed. A session starts it as `npx --offline --yes
--package <pkg>@<version> -- <bin> <args>` with that cache, so it never reaches the network for code after install.
Node is required for npm tool servers; without it the details say so and offer the download kind if the integration has
one.

### D5. Chats get installed tool servers by name and the allowlist grows with them
`start_session` adds one `mcpServers` entry per installed, turned-on integration whose secrets are set: name
`ove-int-<id>` (never a name the person registered elsewhere), command and args from D4 or the download's `bin`, env =
declared secrets read from the keychain. `acp::Allow` becomes a list of `(server, tools)` pairs: the session's own
server with the editor's tools, and each integration's server with exactly its declared `tools`; a tool not declared is
refused, as today. The chat's activity lines name the integration for its calls. A server that fails to start is
dropped from that session and reported (ACP agents start MCP servers themselves; the app checks the command exists and
the secrets are present before passing it, and reports the agent's tool-start errors when it gives them).

*Alternative:* the app as an MCP proxy that starts the servers and forwards calls (enforcing the tool list and logging
every call itself). Stronger control, but a second MCP hop for every call and a long-lived process per server; kept
as the path if an agent ignores the allowlist.

### D6. Secrets in the keychain, one entry per integration and variable
Service `OpenVideoEditor Integrations`, account `<id>/<ENV>`, through the same keychain crate the API keys use. Read
only when a session starts the server; never sent to the web view after saving (the UI gets `set: bool`).

### D7. What the app can and cannot promise
It can: verify every byte against the registry, show declared permissions, keep secrets out of files, start servers
only for sessions the person opened, stop them with the session, and grant only declared tools. It cannot: stop a tool
server from reaching undeclared hosts or files. The details and the install confirmation say so in one sentence;
unreviewed integrations get a second sentence. This matches how the chat already treats agents' own settings (D5 of
add-local-agents-and-onboarding).

### D8. Settings → Integrations and the command line share one core
A `ove_tools::integrations` module (fetch/verify index, plan install, install, update, remove, on/off, list) is used
by Tauri commands (`integrations_list`, `integration_details`, `integration_install`, …) and by `ove integrations`. The
agent tool registry gets `list_integrations` and `read_integration` (read-only). The UI follows the Skills section's
structure: list with search and kind filter, details drawer, install confirmation with the permissions list, update
offers with a permissions diff.

### D9. Compatibility with the skills catalog
The address setting moves from the skill store's `settings.json` to an app-level `integrations.registry` setting, with
the old value migrated once. When the address serves an older catalog (`entries` and no `format`), its entries are shown
as skill-only integrations and installed by the existing catalog code. `OVE_SKILLS_CATALOG` keeps working; a new
`OVE_INTEGRATIONS_REGISTRY` wins over it.

## Risks / Trade-offs

- [A tool server exfiltrates files or keys] → review before the reviewed mark, declared permissions shown, secrets only
  to the server that declared them, plain warning for unreviewed ones; the proxy (D5 alternative) and signed indexes
  are the next steps if abuse appears.
- [An npm package is unpublished or replaced] → exact version + integrity; installs keep the verified cache, so an
  installed integration keeps working; a missing version fails the registry's CI on the next change.
- [An agent ignores the permission allowlist] → Codex runs some tools without asking (task 3.7 of
  add-local-agents-and-onboarding); for those agents the details say their own settings decide, as the chat note does.
- [Registry spam] → one integration per PR, review required for the reviewed mark, unreviewed ones listed below
  reviewed ones and filtered out by default.
- [Index grows] → 4 MB cap; at that point split the index by first letter (format 2).

## Migration Plan

1. Ship the store, verification and CLI behind the Integrations section; the default registry address points to the
   public repository, which starts with the template integration and the 3 starter skills as one skill-pack
   integration.
2. Migrate the skills catalog address setting on first start (D9).
3. Rollback: removing the section leaves installed skills as catalog skills; tool servers stop being offered to chats.

## Open Questions

- The npm cache layout (`_cacache`) is npm's internal format; if reading the integrity from it proves brittle across npm
  versions, verify the package tarball's SHA-512 against `integrity` by downloading it once with `npm pack` instead.
- Whether the registry's maintainers are the app's maintainers or a separate team (CODEOWNERS content): the owner's
  call before the first outside submission.
