# Proposal: add-integrations-marketplace

## Why

People who edit with OpenVideoEditor want to bring in the services they already use: a stock or music library, a
transcription vendor, a brand kit, a place to publish. Today every such service must be built into the app by its
maintainers (Pexels, fal.ai, ElevenLabs are). Other developers have no way to extend the editor, and people have no
place to find extensions.

The app already has the two halves of a safe extension point: skills (text playbooks agents read, installed from a
SHA-pinned catalog, add-agent-skills-and-connectors) and agents that call tools over MCP (the in-app chat starts an
agent with a list of MCP servers). This change joins them into a marketplace: anyone can publish an integration in a
public registry, and people install it from the app in one step, with its permissions shown first.

## What Changes

**Integrations and their manifest**
- An integration is a manifest plus at most two kinds of content: a skill pack (one or more skills) and one MCP tool
  server. The manifest names the publisher, licence, version, what the integration may reach (network hosts, files),
  the secrets it needs (for example an API key) and how its tool server starts.
- Tool servers run as separate processes started by the agent session that uses them, never inside the editor. They
  start from a pinned npm package version (checked against its registry integrity hash) or from a pinned download per
  platform (checked against its SHA-256).

**Public registry**
- A public repository, `webxlr8/openvideoeditor-integrations` (MIT), holds the integrations' manifests and skill
  files, the manifest schema, a template integration, a contributor guide, and CI that checks every submission
  (schema, unique ids, pinned versions and hashes, licence, no secrets in the repository). CI builds one signed-off
  index file that the app reads.
- Publishing is a pull request reviewed by the registry's maintainers. Reviewed integrations are marked as reviewed;
  the app shows that mark and the publisher.

**In the app**
- Settings → Integrations: browse and search the registry, read an integration's details and permissions, install,
  update, turn off and remove it, and enter its secrets (kept in the operating system's keychain).
- Installing a skill pack writes its skills to the skill store as catalog skills (the existing update and edit rules
  apply). Installing a tool server records it; the in-app chat then offers its tools to the agent it starts, and the
  person can also add it to Claude Code, Codex and Cursor through the existing Connect flow.
- Command line: `ove integrations list|show|install|update|remove|off|on`. Agents can list and read integrations but
  not install them: installing runs third-party code and needs the person.
- The existing skills catalog setting becomes the registry address; a catalog in the old format still works.

**Out of scope:**
- Code inside the editor's window or process (panels, renderer plugins, effects). Integrations are text and separate
  processes only.
- Ratings, reviews, accounts, payments and paid integrations.
- A hosted service: the registry is static files in a Git repository.
- Remote (HTTP) MCP servers and OAuth sign-in for them; Python (`uvx`) and other runtimes for tool servers.
- The built-in assistant (API key) calling integration tools: it has no MCP client yet; a follow-up change.
- "Publish to…" export destinations as a separate step (an integration can still offer a publish tool to agents).

References: docs/spec/agents.md and docs/spec/mcp-tools.md (the agent tool contract the tool servers sit next to);
this change extends add-agent-skills-and-connectors (skill store, catalog, Connect) and add-local-agents-and-onboarding
(the in-app chat's agent sessions).

## Capabilities

### New Capabilities
- `integrations`: finding, installing, updating, turning off and removing integrations in the app and the command
  line; permissions and secrets; how installed tool servers reach agents.
- `integration-registry`: the published registry: manifest format, index format and its checks, the rules a
  submission must pass, and how the app verifies what it downloads.

### Modified Capabilities
- None. The skills catalog's requirements (add-agent-skills-and-connectors, `agent-skills`) are not archived into a main
  spec yet; compatibility with the older catalog format is a requirement of `integrations` instead.

## Impact

- New crate area for integrations (manifest parsing and checks, the integration store, installing npm and download
  tool servers) next to `crates/ove-tools/src/skills/`; the in-app chat's session start
  (`apps/desktop/src-tauri/src/local_agent.rs`, `crates/ove-agents/src/acp.rs`) adds installed tool servers;
  Settings gains an Integrations section; `ove integrations` in `crates/ove-cli`.
- Secrets use the keychain support the API keys already use.
- A new public repository under `webxlr8` with its own CI (GitHub Actions).
- No new runtime dependency in the app: npm tool servers use `npx`, as the chat connectors already do.
