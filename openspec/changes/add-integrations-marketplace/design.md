# Design: add-integrations-marketplace

## Context

See proposal.md (Why). What exists today:

- Skill store and catalog (`crates/ove-tools/src/skills/`): skills live in `<library>/.skills/<id>/SKILL.md` with a
  ledger of origin and SHA-256; `catalog.rs` fetches a JSON catalog (`{entries: [{id, name, description, sha256,
  path}]}`, at most 1 MB and 500 entries) over HTTPS, shows a preview, and installs only when the entry still pins the
  hash the person saw (`skill.changed`); updates never overwrite edits. Address: Settings or `OVE_SKILLS_CATALOG`.
- In-app chat with an installed agent (`apps/desktop/src-tauri/src/local_agent.rs`, `crates/ove-agents/src/acp.rs`):
  `session/new` passes `mcpServers` (today only the session's own `ove mcp --project … --turn …`, named
  `ove-chat-<8 hex>`, with `env: []`). `Session::answer` grants ("allow once") any permission request for a tool of
  that server on the allowlist (`acp::Allow`) and refuses everything else, which is safe because of
  add-local-agents-and-onboarding D6: the chat offers no shell, file or network tool, so the worst injected text can do
  is an undoable timeline edit. `in_chat` (`crates/ove-tools/src/lib.rs`) also keeps spending tools, `add_media` and the
  export tools out of the chat.
- Connect (`crates/ove-agents/src/clients.rs`, `lib.rs`) writes the editor's server into Claude Desktop, Cursor,
  Claude Code and Codex configurations, and removes only its own entry.
- Already in the workspace: the keychain crate the API keys use, HTTPS fetching, SHA-256/SHA-512, tar, gzip, zip,
  verified extraction of named archive members (`crates/ove-models/src/archive.rs`), and ed25519 signature checks
  (`crates/ove-generate/src/catalog/remote.rs`, `verify`). No new dependency is needed.

## Goals / Non-Goals

**Goals:**
- A developer can publish an integration with one pull request, and a person can install it in one step. No code of an
  integration runs inside the editor.
- Every byte installed is pinned by the registry and checked on this computer.
- The editor's guarantees hold. Chats edit only the open project, through the editor's tools. An integration's tools
  run only after the person allows them in that chat, are attributed, and can be turned off.

**Non-Goals:**
- Sandboxing tool servers. They run with the person's rights, like any program the person installs. The app states
  this and shows the declared permissions, but cannot enforce them (D8).
- Serving the registry from our own server; signing the index in v1 (D2).

## Decisions

### D1. An integration is a manifest, skills and at most one tool server

`integration.json` (schema `schema/integration.v1.json` in the registry repository):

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
    "node": { "package": "@example/ove-music-mcp", "version": "1.2.0",
              "tarball": "https://registry.npmjs.org/@example/ove-music-mcp/-/ove-music-mcp-1.2.0.tgz",
              "integrity": "sha512-…", "bin": "dist/server.js" },
    "tools": ["search_tracks", "license_track"]
  },
  "permissions": { "network": ["api.example.com"], "files": "own" },
  "secrets": [{ "env": "EXAMPLE_MUSIC_KEY", "label": "API key", "url": "https://example.com/keys" }]
}
```

- `server` is either `node` (a package file at an HTTPS address, on npm's registry or a GitHub release, with its exact
  version, its SHA-512 `integrity` and the file to run) or
  `download` (`{"macos-arm64": {url, sha256, bin}, "windows-x64": {url, sha256, bin}}` of a single executable or a
  `.tar.gz`/`.zip`).
- `tools` lists the tool names the server offers; nothing else is ever allowed (D5).
- `files` is `none`, `own` (only the integration's own folder, D6) or `any`. It is declared for the person to read.

*Alternatives:* WebAssembly components, which are sandboxed but have no MCP ecosystem and need a runtime shipped with
the app; Python through `uvx`, which most existing MCP servers use but which needs a second runtime found and pinned,
so it is the first follow-up; remote HTTP MCP servers with OAuth, which need a sign-in flow, so they come later.

### D2. The registry is static files in the public repository

`webxlr8/openvideoeditor-integrations`:

```
integrations/<id>/integration.json, integrations/<id>/skills/<name>/SKILL.md
schema/integration.v1.json, schema/index.v1.json
template/            one skill + a TypeScript MCP server, bundled with esbuild (no runtime dependencies)
tools/check.mjs      every check; CI and local
tools/build-index.mjs
index/v1.json        built, never edited by hand
reviewed.json        maintainers only (CODEOWNERS): id → reviewed manifestSha256 and skill hashes
revoked.json         maintainers only: id → reason
README.md            what integrations do, status, and a catalogue generated from the index
CONTRIBUTING.md      submission steps, the review checklist, the target review time
SECURITY.md          how to report an integration; how takedown works
LICENSE              MIT for the repository; integrations/<id>/ is under that manifest's licence
```

Checks run on `pull_request` with a read-only token and never on `pull_request_target`, because they download URLs from
the submission. They cover: the schema, id format and uniqueness, one integration per pull request, exact versions,
the `tarball`'s SHA-512 equal to `integrity` (and, for a file on npm's registry, equal to what npm says for that
version), a tarball with no `dependencies` and no
`preinstall`/`install`/`postinstall` scripts, downloads reachable with matching SHA-256, an SPDX licence on the OSI
list, a secret scan, valid skill frontmatter, the reference product's names absent (the app repository's hard rule),
and an index size check that fails at 3 MB.

`index/v1.json` is committed in the pull request, and CI checks that it equals a fresh build:
`{format: 1, integrations: [{manifest, manifestPath, manifestSha256, skills: [{path, sha256}], reviewed}],
revoked: [{id, reason}]}`. An integration is `reviewed` only when its manifest and every skill hash equal the ones in
`reviewed.json`, so any change to the server, the permissions or a skill's text drops the mark until a maintainer
reviews it again. Skills can carry prompt injection, which is why their text counts.

The app reads `https://raw.githubusercontent.com/webxlr8/openvideoeditor-integrations/main/index/v1.json` (default
address, at most 4 MB). It verifies every skill file and manifest it fetches against the index's hashes, so a cached
copy that differs from what the index pins fails the check, and the person is told to try again in a few minutes. (A
committed index cannot name its own commit, so there is no `built` field.) For a builder's local tests, the address
may also be a `file://` path or `http://localhost`; every other address must be HTTPS.

The index is not signed in v1. Trust rests on HTTPS to GitHub, branch protection and review. Signing (ed25519 over the
index, with the existing `remote::verify` and a key built into the app) follows once the owner holds a release key.

*Alternatives:* a registry service with accounts, uploads and moderation (out of scope); npm search by keyword (no
review, no pinning, anyone can claim to be an integration); CI writing the index to `main` (needs a write token in a
workflow that handles submissions).

### D3. The registry is fetched only when the person asks

Settings → Integrations, its Try again button and `ove integrations` fetch the index. Nothing fetches it at startup or
in the background, so the alpha release check "no network connection without a key" and the cold start and idle memory
budgets are unchanged. A fetched index is kept in memory for the open Settings page only.

*Alternative:* a daily check for updates, which would be convenient but breaks the "no connection without asking"
promise. Updates are offered when the person opens the page.

### D4. One store, two kinds of content; install pins what the person saw

`<config>/integrations/<id>/` holds the installed `integration.json`, a ledger (version, hashes, installed at, on/off,
"don't ask") and the tool server in `server/`. Skills go to the existing skill store with origin
`Integration { id, registry }`, so the existing list, read, export and update rules apply. An integration that is turned
off hides its skills from the skill index; they stay on disk.

Install takes the `manifestSha256` the person saw in the details, as the skills catalog does. If the index pins
something else by then, install is refused with `integration.changed`. Install is all or nothing: everything is
downloaded and verified into `<config>/integrations/.staging-<id>/`, then renamed into place. Skills are written last,
and the installer undoes the ones it wrote if a later step fails.

*Alternative:* installing skills into a separate store. That would duplicate the skill store's update and edit rules,
so it was not chosen.

### D5. Node tool servers: the pinned package file, checked and unpacked by the app

The app downloads `tarball`, checks its SHA-512 against `integrity` in Rust, and extracts it with the existing tar and
gzip code, refusing members that escape the folder and symbolic links. It runs `node <server>/<bin>`, with no `npx`,
no npm cache and no install scripts. The registry has already refused packages with dependencies or install scripts,
so the tarball is everything that runs. The file may live on npm's registry or anywhere else over HTTPS (a GitHub
release, for publishers without an npm account). Node.js is required for these tool servers. Without it, the
details say so and
offer the download kind if the integration has one.

*Alternatives:* `npx --offline` with a per-integration npm cache. Rejected: `npx` installs dependencies by version
range and runs their install scripts, and npm's cache format is private, so "every byte pinned" would not hold. Also
rejected: `npm pack` plus a hash, which has the same dependency gap.

### D6. How a tool server reaches the project

Tool servers never receive the project's folder, and they never write the project. Each server gets its own output
folder, `<config>/integrations/<id>/out`, in `OVE_INTEGRATION_OUT`. Its tools return paths of files in that folder,
for example a downloaded track.

In the chat, the editor's `add_media` is allowed for files inside an installed integration's output folder and for
nothing else, so the agent imports the result through the editor's own tool as one undoable revision. The integration's
skill tells the agent to do that. Outside the chat, agents use `add_media` as today.

The document still changes only through apply operations (`openspec/config.yaml`).

*Alternatives:* giving the server the project folder (it could write the project behind the document pipeline);
returning file bytes through MCP (large media through the agent's context).

### D7. Starting servers: `ove integrations serve <id>`

Every integration server is started as `ove integrations serve <id>`, through the same program path `ove mcp` uses
(`ove_program`). It re-checks the installed files' hashes and refuses when the integration is off or revoked. It reads
the declared secrets from the keychain, sets `OVE_INTEGRATION_OUT`, then starts the server with them as its
environment and passes MCP through. The in-app chat and Connect (Claude Code, Codex, Cursor) both use this command, so
secrets never appear in ACP messages or in another app's configuration files. The proxy option from the review
(forwarding and enforcing every tool call) would live here later.

*Alternatives:* putting secrets in `session/new`'s `env` (every value would pass through the agent's process);
writing them into other apps' configurations (files the app does not control).

### D8. The person allows integration tools, once per chat

`acp::Allow` becomes a list of `(server, tools, auto)` entries. Only the editor's own server has `auto`. The first time
in a chat that an agent asks to use an integration's tool, the chat shows a card: "Music Library wants to use
search_tracks (reaches api.example.com)", with Allow for this chat and Refuse. A per-integration "Don't ask" switch is
off by default.

Integration tools whose ACP kind is `fetch`, `delete` or `move`, which `permits` refuses today, go through the same
card. Undeclared tools are refused as today. This amends add-local-agents-and-onboarding D6 layer 2: the chat may now
offer network tools, but only ones the person installed and allowed in that chat.

What the app cannot promise: that a tool server stays within its declared hosts and files, or that an agent which runs
tools without asking honours the allowlist. Codex, for example, follows its own settings (task 3.7 of
add-local-agents-and-onboarding). The details and the install confirmation say this in one sentence each.

*Alternative:* auto-granting installed integrations' tools. Rejected because text in media, a skill or a tool's output
could then make the agent send project frames or transcripts away, or spend money, with nobody asked.

### D9. Revoked integrations

`revoked` in the index lists ids with a reason. When the app reads the index, it turns off any installed integration on
the list, removes its servers from new chats and from Connect entries, and tells the person why, with Remove offered.
`ove integrations serve` refuses a revoked integration once the app has seen the list.

*Alternative:* a separate revocation feed checked in the background, which conflicts with D3.

### D10. One core for Settings, the command line and agents

`ove_tools::integrations` handles the index (fetch, verify), install planning, install, update, remove, on/off,
serve and list. Tauri commands and `ove integrations` use it. The agent tool registry gets `list_integrations` and
`read_integration`, both read-only; installing is for the person. The UI follows the Skills section: a list with
search, a kind filter and reviewed entries first, a details drawer, an install confirmation listing permissions, which
agents get the tools (installed agents, not the built-in assistant yet) and that Node.js tool servers need Node.js, and update
offers with a diff of permissions, secrets and tools.

*Alternative:* letting agents install integrations. Rejected: that would run third-party code on the agent's say.

### D11. Compatibility with the skills catalog

The address setting moves from the skill store's `settings.json` to an app setting, `integrations.registry`, and the
old value is migrated once. When the address serves an older catalog (`entries` and no `format`), its entries are shown
as skill-only integrations and installed by the existing catalog code. `OVE_SKILLS_CATALOG` keeps working; a new
`OVE_INTEGRATIONS_REGISTRY` takes precedence over it.

*Alternative:* two separate settings. Rejected: people would have to know which kind of source an address is.

## Security review (task 0.1, 2026-12-14)

An independent review of this design found 4 high, 8 medium and 3 low findings. Each is adopted below as part of the
design; the tasks carry them.

**High**
1. *One integration could take another's secrets through `serve`* (start `ove integrations serve other-id` with
   `NODE_OPTIONS=--require …` or `DYLD_INSERT_LIBRARIES`). `serve` clears the environment and passes only the declared
   secrets, `OVE_INTEGRATION_OUT`, a minimal `PATH`, home and temp folders and locale. It runs Node by the absolute path
   recorded at install, with `--no-addons`. Secret names may not start with `NODE_`, `DYLD_`, `LD_` or `OVE_`, or be
   `PATH`. On Windows, Credential Manager has no per-app access control; the install warning says so.
2. *Whole-archive extraction is new code* (`archive.rs` extracts named, pinned members only). Extraction refuses:
   - absolute paths, `..`, `C:` and UNC paths, backslashes, `:` (Windows alternate data streams), reserved Windows names
     (CON, NUL, …), trailing dots or spaces, and names that collide when case is ignored;
   - hard links, symbolic links and device files;
   - archives over a total size or entry count cap.

   It strips setuid bits and makes only `bin` executable. `bin` must stay inside the folder and must not be
   `.cmd`/`.bat`/`.ps1`/`.lnk`. One test fixture per rule.
3. *Injected text can misuse an allowed tool* (for example, a search whose query is the whole transcript). The Allow
   card shows the call's arguments. A manifest may mark tools `asks: "always"` (upload, publish, spend): those ask on
   every call and are never covered by "Don't ask". "Don't ask" is not offered for unreviewed integrations.
4. *Integration skills reach agents that have a shell* (`read_skill` over `ove mcp` for Claude Code or Codex). Skills of
   an integration are served only while it is on, labelled "third-party: <publisher>". Over `ove mcp` (agents with
   shells) only skills of reviewed integrations are listed.

**Medium**
5. *The `add_media` exception could import private files through links.* It canonicalises the path, refuses symbolic
   links and files with more than one hard link, and requires a successful media probe.
6. *Servers inherit the editor's macOS privacy grants* (Files & Folders, Screen Recording, microphone), because the app
   counts as responsible for them. The install warning states it; starting them disclaimed is a follow-up.
7. *Downloads skip Gatekeeper and SmartScreen.* At install, macOS checks the code signature and Windows checks
   Authenticode. The manifest may pin a team (`macosTeamId`) or publisher, and reviewed downloads must be signed.
8. *The registry's CI ran the submitter's own checker.* The submission workflow checks out the checker from the base
   branch and reads only `integrations/<id>/` from the pull request, plus the regenerated `index/v1.json` and
   `README.md`; it fails any other change. Actions are pinned by commit, with no cache. Changes to tools, schemas or
   workflows need code-owner review, and CODEOWNERS covers itself.
9. *Revocation is slow under D3.* When a chat would start integration servers, the app first fetches the index's
   revoked list (the person accepted that network use by installing). If that fails, the chat starts and says the
   revocation check could not be made.
10. *Servers outlive the chat.* `serve` exits when its input closes, ends its child, and watches its parent: a Job
    Object on Windows, and on macOS a check that the parent is alive. Turning an integration off or revoking it ends
    running instances.
11. *Programs found by search.* `serve` and the programs written into other apps' configurations are absolute paths. On
    Windows only a real `node.exe` is accepted, never a `.cmd` or `.bat` shim.
12. *Predictable server names and loose title matching.* Servers are named `ove-int-<id>-<8 hex per session>`, and
    integration tools are matched only by their structured name, without the title fallback. The name keeps at most
    the id's first 24 characters, so `mcp__<server>__<tool>` stays within the 64 characters agents allow for a tool
    name; the session maps the name back to the whole id.

**Low**
13. *Publisher text is shown as given.* Manifest fields render as text, only https links open, and ids and publisher
    names that are reserved or mix lookalike Unicode are refused.
14. *Secrets could leak through stderr.* Known secret values are removed from stderr before it is logged or shown.
15. *Wording.* The proposal now matches D5 (no `npx`) and D2 (the index is not signed in v1).

Stated plainly, not fixed: same-user processes are not isolated from each other, so one integration could rewrite
another's files or the skill store. The install warning says integrations run with the person's rights.

## Security review of the implementation (task 5.2, 2026-12-15)

An independent review of the branch's code found 1 high, 3 medium and 6 low findings, plus three from automated
reviews of single commits. Fixed, each with a test:

- **H1** An integration's Allow was decided from the model-filled `rawInput` when Claude's `toolName` named another
  tool (`Bash`, another server's), so a forged `server`/`tool` could pass through an integration's Allow or "Don't ask".
  A `toolName` now decides alone; `rawInput` counts only without one and never when the call is a command.
- **M1** `serve` checked the integration only at start: it now ends the server within a second of the integration being
  turned off, revoked or removed.
- **M2** The Windows Authenticode check never bound its path (`-Command` joins trailing arguments into the script): the
  path now goes in through the environment, and PowerShell is run from System32.
- **M3** macOS accepted any `anchor apple generic` signature, Apple Development certificates included: servers must be
  Apple's own code or carry a Developer ID Application signature.
- **L1** The chat's `add_media` imports the canonical path it checked, not the string it was given.
- **L3** One revocation entry the app could not read dropped the whole list; revocations now apply entry by entry.
- **L4** Ledger writes use a temporary name of their own per process and write.
- **L6** Only a registry on this computer may serve tool servers over http.
- **Item 13** Names and publishers that change under NFKC, mix Latin with another script, or use IPA, phonetic or
  small-capital letters are refused, in the app and in the registry's checks; the app's own name (after folding
  accents, confusable letters and digits) is kept for reviewed entries.
- **Item 4** A skill mentioned to a local agent (with a shell) must come from a reviewed integration.
- **Item 1** The details say on Windows that Credential Manager has no per-app access control.

Accepted, stated plainly:

- **L2** A same-user process can edit an integration's ledger (its Node.js path, its file hashes) and so receive that
  integration's secrets when it next starts. This is the "same-user processes are not isolated" limit above; the
  install warning says integrations run with the person's rights.
- **L3** `serve` does not ask the registry itself, so an integration used only from Claude Code, Codex or Cursor is
  revoked the next time the app's chat or Settings → Integrations, or an `ove integrations` command, reads the list.
  Any registry the person points the app at can revoke any id (a denial of service only).
- **L5** An agent with a shell can run `ove integrations install <id> --yes --sha256 <hash>` itself; its own command
  approval is the gate. The docs say so.
- **L6** The Allow card cuts arguments at 4,000 characters (it says so); stderr redaction does not catch secrets
  shorter than 4 characters or split across lines; exporting a skill to other agents is the person's own action and is
  not gated by review.

## Risks / Trade-offs

Each risk is followed by how it would be detected and what limits the damage.

- **A tool server sends away files or keys.**
  - Detected by: reports through SECURITY.md, review of the source at the pinned version, and the network hosts
    declared on the details page.
  - Limited by: the reviewed mark is bound to hashes, revocation (D9), secrets go only to the server that declared
    them, tools need the person's Allow (D8), and unreviewed integrations carry a warning.
- **An npm package version is unpublished or replaced.**
  - Detected by: the registry's CI comparing integrity on every change, and the app's SHA-512 check on install.
  - Limited by: installs keep the verified files, so an installed integration keeps working.
- **An agent ignores the allowlist.**
  - Detected by: the stand-in agent refusal suite, extended to an integration server that offers an undeclared tool.
  - Limited by: the details say the agent's own settings decide, as the chat's note already does.
- **macOS asks for keychain access when `ove` reads an item the app created.**
  - Detected by: task 5.1 on a signed build.
  - Fix: one keychain access group for both programs.
- **Downloaded executables skip Gatekeeper and SmartScreen**, because the app's own download does not mark them as
  coming from the internet.
  - Detected by: the details state it.
  - After v1: decide whether reviewed integrations must ship signed binaries.
- **The registry repository is compromised.**
  - Detected by: branch protection and audit alerts.
  - Limited by: moving to a signed index with an offline key.
- **Registry spam.**
  - Detected by: review queue size.
  - Limited by: one integration per pull request, reviewed entries listed first, and unreviewed ones hidden unless the
    person shows them.
- **The index grows.**
  - Detected by: the CI size check, which fails at 3 MB (the app's cap is 4 MB).
  - Fix: split the index (format 2).

## Migration Plan

1. Build the registry repository first (task group 1): it changes no app code. It starts with the template, the 3
   starter skills as one skill pack, and two tool integrations we build: one that needs no key (search over openly
   licensed media) and one that needs a key, to exercise the secrets flow.
2. Ship the store, verification, the serve command and the command line, then Settings → Integrations, in alpha.3
   (not alpha.2).
3. Migrate the skills catalog address on first start (D11).
4. Rollback: removing the section leaves installed skills as catalog skills, and chats stop getting integration
   servers.

## Open Questions

- Who the registry's maintainers are (CODEOWNERS), and the review time CONTRIBUTING promises: the owner's call before
  the first outside submission.
- "OpenVideoEditor" is a working name. The registry's address bakes it in publicly; a later rename relies on GitHub's
  redirects.
