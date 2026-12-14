# Tasks: add-integrations-marketplace

## 1. Registry repository (webxlr8/openvideoeditor-integrations)

- [ ] 1.1 Create the public repository (MIT) with the layout of design D2: `schema/integration.v1.json`,
      `schema/index.v1.json`, `CONTRIBUTING.md`, `docs/building.md`, `CODEOWNERS`, `reviewed.json`, issue and pull
      request templates. Verify: the repository exists, is public, and its README links the guide.
- [ ] 1.2 Write `tools/check.mjs` (schema, id format and uniqueness, one integration per pull request, exact versions,
      npm integrity against the npm registry, download SHA-256, SPDX/OSI licence, secret scan, skill frontmatter).
      Verify: a fixture test per check, each with a passing and a failing case.
- [ ] 1.3 Write `tools/build-index.mjs` and the workflows: checks on pull requests; index build on `main` (format 1,
      commit, hashes, `reviewed` from `reviewed.json`, a changed server or permissions drops the mark). Verify: a test
      that an added host removes `reviewed`; the workflow builds `index/v1.json` on the first merge.
- [ ] 1.4 Template integration (one skill, a TypeScript MCP server with one tool, published to npm under the owner's
      scope or kept as a local example if the owner has no npm scope yet) and the starter skills as one skill-pack
      integration. Verify: both pass `check.mjs`; the index lists them.

## 2. Core: manifest, index, store

- [ ] 2.1 `ove_tools::integrations`: parse and validate the manifest and the index (format check, 4 MB cap, older
      skills catalog read as skill-only entries). Verify: unit tests for valid, invalid, newer-format and old-catalog
      inputs.
- [ ] 2.2 Install plan and verified install into a staging folder with all-or-nothing rename; skills written with origin
      `Integration`; undo on failure. Verify: tests against a local registry server for match, tampered skill,
      tampered download, platform missing, and that a failure leaves no files.
- [ ] 2.3 npm tool servers: prepare into the integration's own npm cache with the pinned version, check the integrity,
      start offline (design D4). Verify: an integration test with a local npm registry (verdaccio-free: a static
      tarball server) for a match and an integrity mismatch; skipped with a message when Node is not installed.
- [ ] 2.4 Download tool servers (single executable, `.tar.gz`, `.zip`) per platform with SHA-256. Verify: tests for
      each archive kind and a hash mismatch.
- [ ] 2.5 Update (permissions, secrets and tools diff; edited skills kept as copies), on/off, remove (files, secrets,
      Connect entries, unedited skills). Verify: ledger state tests and a remove test that leaves nothing behind.
- [ ] 2.6 Secrets in the keychain (design D6). Verify: set, read-for-start, remove; the value never appears in the
      details sent to the UI.

## 3. Agents get the tools

- [ ] 3.1 In-app chat: add `ove-int-<id>` servers to `session/new` for installed, turned-on integrations with their
      secrets set; `acp::Allow` holds one entry per server with its declared tools. Verify: tests that a declared tool of
      an integration server is granted and an undeclared one refused, and that a missing secret leaves the server out
      with a chat notice.
- [ ] 3.2 Chat activity names the integration for its calls; a server that fails to start is reported in plain words.
      Verify: UI test with the mock bridge.
- [ ] 3.3 Connect an integration's server to Claude Code, Codex and Cursor from its details (reusing `clients.rs`),
      removed again on remove. Verify: tests with temporary configuration files.
- [ ] 3.4 Agent tools `list_integrations` and `read_integration` (read-only) and the agent guide's paragraph on asking
      the person to install. Verify: tool registry tests on the MCP and in-app surfaces.

## 4. Settings → Integrations and the command line

- [ ] 4.1 Tauri commands over the core (list, details, install, update, remove, on/off, set secret, registry address).
      Verify: command tests; bindings regenerated.
- [ ] 4.2 Settings → Integrations: list with search, kind filter and reviewed-first order; details with permissions,
      tools, skills and secrets; install confirmation (unreviewed warning); update offers with the diff; offline state.
      Verify: UI tests for each scenario of specs/integrations; strings through `t()`.
- [ ] 4.3 `ove integrations list|show|install|update|remove|off|on` with `--yes` for install and update, `--json`.
      Verify: CLI integration tests against a local registry.
- [ ] 4.4 Registry address setting, `OVE_INTEGRATIONS_REGISTRY`, migration of the skills catalog address. Verify:
      migration test; the old catalog format test.

## 5. Checks in the built app

- [ ] 5.1 On macOS and Windows: install the template integration from the public registry, set its secret, ask the
      in-app chat to use its tool, turn it off, update it from a changed local registry, remove it. Record results.
- [ ] 5.2 Security review of the change (the `security-review` skill) before release: secrets, verification, the
      allowlist, process lifetime. Record findings and fixes.
- [ ] 5.3 Docs: `docs/integrations.md` (for people) and a pointer to the registry's builder's guide; release notes.
