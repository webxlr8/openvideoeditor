# Tasks: add-integrations-marketplace

## 0. Before building

- [x] 0.1 Security review of this design (the `security-review` skill) and record findings in design.md; again after
      group 3 and before release (5.2).
- [x] 0.2 Add the change to the waves table in `docs/03-architecture-plan.md` §4.1 (after unify-agent-tool-layer,
      add-agent-skills-and-connectors and add-local-agents-and-onboarding) and note the amendments in those changes'
      design.md (skills: "a marketplace" is no longer a non-goal; local agents D6 layer 2: integration tools by the
      person's Allow, design D8). Verify: `openspec validate --strict` for all three.

## 1. Registry repository (webxlr8/openvideoeditor-integrations)

- [x] 1.1 Create the public repository (MIT) with the layout of design D2: schemas, README with an honest status line
      ("not installable yet" until a tester build can install), CONTRIBUTING (review checklist, target review time),
      SECURITY.md, CODEOWNERS, `reviewed.json`, `revoked.json`, issue templates (submit, request, report). Verify: the
      repository exists and is public; branch protection on `main` requires the checks and a review.
      Done (2026-12-14): https://github.com/webxlr8/openvideoeditor-integrations (public, MIT). `main` requires a
      code-owner review (CODEOWNERS: azharudh33n; GitHub cannot name an organisation there); status checks are not
      required by name because the workflows run only for the paths they cover. Private vulnerability reporting is on.
- [x] 1.2 `tools/check.mjs`: schema, id format and uniqueness, one integration per pull request, exact versions, the
      package file's SHA-512 against `integrity` (and npm's metadata for files on npm's registry), no dependencies or install scripts, download SHA-256, SPDX/OSI
      licence, secret scan, skill frontmatter, the reference product's names, index equals a fresh build, size under
      3 MB. Verify: a fixture test per check, each with a passing and a failing case.
      Done: 24 fixture tests (`npm test`), each check with a passing and a failing case; plus tar tricks (PAX/GNU
      headers, repeated and non-canonical names) after an automated security review. Blocked names are kept as
      SHA-256 hashes in `tools/blocked-names.sha256`, empty until the owner adds them.
- [x] 1.3 `tools/build-index.mjs` and the workflow (`pull_request`, read-only token): `reviewed` only when hashes equal
      `reviewed.json`; `revoked` from `revoked.json`; README catalogue generated. Verify: tests that a changed skill
      drops `reviewed` and that a revoked id appears with its reason.
      Security review 8: the submission workflow runs the base branch's checker on the pull request's
      `integrations/<id>/` only and fails other changes; Actions pinned by commit; CODEOWNERS covers itself.
      Done: the index is committed and must equal a fresh build; tests for a changed skill and an added host dropping
      `reviewed` and for revoked entries. A test pull request (#1 in the registry, closed) was refused for changing
      `tools/`.
- [x] 1.4 Template integration (one skill, a TypeScript MCP server bundled with esbuild, one tool writing a file to
      `OVE_INTEGRATION_OUT`), the 3 starter skills as one skill pack, and two tool integrations: openly licensed media
      search (no key) and one needing a key. Their package files are attached to the repository's GitHub releases
      (`node` kind); npm publishing under the owner's scope can come later. Verify: all pass `check.mjs`; the index
      lists them; the starter pack and the two tools are in `reviewed.json`.
      Done: `starter-skills`, `example-color-card` (the template), `wikimedia-commons` (no key) and `freesound` (a key)
      pass every check with downloads; their package files are release assets of the registry. Wikimedia Commons was
      run live (search, then a 3.3 MB download with attribution); Freesound's real search needs a key (missing-key and
      refused-key answers checked). All four are in `reviewed.json`.

## 2. Core: manifest, index, store

- [x] 2.1 `ove_tools::integrations`: parse and validate the manifest and the index (format, 4 MB cap, older skills
      catalog read as skill-only entries, `file://` and `http://localhost` only for local tests). Verify: unit tests for
      valid, invalid, newer-format, old-catalog, plain-HTTP-refused inputs.
- [x] 2.2 Install plan and verified install (manifest hash the person saw, staging folder, all-or-nothing rename,
      skills with origin `Integration`, undo on failure); every fetched file checked against the index's hashes
      (design D2: no `built` field). Verify: tests
      against a local registry for match, tampered skill, tampered package, changed-while-shown, platform missing, and
      that a failure leaves no files.
- [x] 2.3 Node tool servers: download the package file, check SHA-512, extract with member and symlink checks, run
      `node <bin>` (design D5). Verify: tests with a local tarball for match, mismatch, a member escaping the folder, a
      symlink; skipped with a message when Node.js is not installed.
      Security review 2, 11: the extraction rules of design "Security review" 2, one fixture each; Node.js by absolute
      path, `node.exe` only on Windows.
- [x] 2.4 Download tool servers (single executable, `.tar.gz`, `.zip`) per platform with SHA-256. Verify: tests for
      each archive kind, a hash mismatch, an escaping member.
      Security review 7: code signature (macOS) and Authenticode (Windows) checked at install; `macosTeamId` pin.
- [x] 2.5 Update (permissions, secrets and tools diff; edited skills kept as copies), on/off, revoke (design D9),
      remove (files, output folder, secrets, Connect entries, unedited skills). Verify: ledger state tests; a remove test
      that leaves nothing behind; a revoke test.
- [x] 2.6 Secrets in the keychain (design D7). Verify: set, read-for-start, remove; the value never appears in what the
      UI receives.

      Group 2 done (2026-12-14): `crates/ove-tools/src/integrations/` (index, install, extract, secrets), 19 tests in
      `integrations::tests`; the signature check is injected (`SignatureCheck`), the system one is tested on macOS.

## 3. Agents get the tools

- [x] 3.1 `ove integrations serve <id>`: re-check hashes, refuse off or revoked, read secrets, set
      `OVE_INTEGRATION_OUT`, start the server, pass MCP through, end with its parent. Verify: tests that the server gets
      the secret and the folder, that a tampered file or a revoked id is refused, and that the server ends with the
      agent's process tree.
      Security review 1, 10, 14: cleared environment, `--no-addons`, reserved secret names refused, exits with its input
      and parent, ends running instances on off/revoke, secrets removed from stderr.
- [x] 3.2 In-app chat: add `ove-int-<id>` servers (through `serve`) to `session/new` for installed, turned-on
      integrations with their secrets set; `acp::Allow` holds `(server, tools, auto)` entries, auto only for the
      editor's server. Verify: tests that an integration tool is not run before the person allows it, runs after Allow
      for the rest of the chat, an undeclared tool is refused, `fetch`/`delete`/`move` kinds go through the same card,
      and a missing secret leaves the server out with a notice.
      Security review 9, 12: revoked list fetched before integration servers start; `ove-int-<id>-<8 hex>` names;
      structured tool names only.
- [x] 3.3 The Allow card and attribution in the chat; plain-words notice when a server fails to start; the "Don't ask"
      switch. Verify: UI tests with the mock bridge; strings through `t()`.
      Security review 3: the card shows the call's arguments; `asks: always` tools ask every call; no "Don't ask" for
      unreviewed integrations.
- [x] 3.4 `add_media` in the chat accepts files inside installed integrations' output folders only (design D6).
      Verify: tests that such a file imports as one revision and Undo removes it, and that a file elsewhere is refused.
      Security review 5: canonical path, no symbolic links, one hard link, probe must succeed.
- [x] 3.5 Connect an integration to Claude Code, Codex and Cursor through `serve` (no secrets in their files), removed
      again on remove. Verify: tests with temporary configuration files that hold no secret.
- [ ] 3.6 Agent tools `list_integrations` and `read_integration` (read-only) and the agent guide's paragraph on asking
      the person to install. Verify: tool registry tests on the MCP and in-app surfaces.
      Security review 4: integration skills only while on, labelled third-party; over `ove mcp` only reviewed ones.
      Status 2026-12-15: security review 4 and the guide's paragraph are done (e0648e4, tests in
      `crates/ove-tools/tests/integration_skills.rs` and `crates/ove-cli/tests/mcp_integration_skills.rs`). The two tools
      are not added yet: they change the pinned tool lists (`crates/ove-tools/tests/golden/*.json`), which need the
      owner's `UPDATE_GOLDEN=1`. Until then agents with a shell use `ove integrations list|show --json`.

## 4. Settings → Integrations and the command line

- [x] 4.1 Tauri commands over the core (list, details, install, update, remove, on/off, set secret, registry address).
      Verify: command tests; bindings regenerated.
- [x] 4.2 Settings → Integrations: list with search, kind filter, reviewed first; details with permissions, tools,
      skills, secrets, which agents get the tools, Node.js need; install confirmation (unreviewed warning); update offers
      with the diff; offline and revoked states. Verify: UI tests for each scenario of specs/integrations; the e2e layout
      scan includes the section; strings through `t()`.
      Security review 6, 13: the warning states servers run with the person's rights and the app's macOS privacy grants;
      manifest text rendered as text, https links only, lookalike ids and publishers refused.
- [x] 4.3 `ove integrations list|show|install|update|remove|off|on|serve` with `--yes` for install and update, `--json`.
      Verify: CLI integration tests against a local registry.
- [x] 4.4 Registry address setting, `OVE_INTEGRATIONS_REGISTRY`, migration of the skills catalog address. Verify:
      migration test; the old catalog format test; a test that the app makes no registry request at start (the release
      check "no network connection without a key" unchanged).

## 5. Checks in the built app

- [ ] 5.1 On macOS and Windows: install the template from the public registry, set the key integration's secret, ask
      the in-app chat to use a tool (Allow card), import its result, turn it off, update from a changed local registry,
      revoke it in a local registry, remove it. Record results, including any keychain prompt on macOS.
      macOS results 2026-12-15 (Apple M4, release build of this branch, throwaway library and config, the live public
      registry): `ove integrations install wikimedia-commons` and `starter-skills` verified every hash and installed;
      `ove integrations serve wikimedia-commons` started the server and a live `search_media` call returned results in
      0.9 s. The built app's Settings → Integrations listed both installed integrations and the registry's four, with
      reviewed marks, tools, Don't ask, Connect and details (permissions, hosts, secrets, Node.js); two display bugs
      found there were fixed (skill paths shown instead of names; "skills and tools" on a skills-only integration), and
      the starter pack no longer installs copies of the built-in skills. Not done: the Allow card with a signed-in agent,
      a key in the keychain (no test key), the in-app install click (the UI driver needs the window in front), Windows.
- [x] 5.2 Security review after group 3 and before release; record findings and fixes.
- [x] 5.3 Docs: `docs/integrations.md` (for people) linking the registry's builder's guide; release notes for alpha.3.

## Workflow follow-up

- Python (`uvx`) tool servers, then remote HTTP MCP servers with OAuth: the first follow-ups, named in the builder's
  guide so builders of those servers know they are coming.
- The built-in assistant calling integration tools (needs an MCP client).
- A signed index (ed25519, key in the app) once the owner holds a release key.
