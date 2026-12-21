# Integrations

Integrations are add-ons that other people publish for OpenVideoEditor: skills (playbooks agents read), and sometimes
a tool server that gives agents new tools, for example stock-music search or a voice service. They come from a public
registry, [webxlr8/openvideoeditor-integrations](https://github.com/webxlr8/openvideoeditor-integrations), which anyone
can submit to. To build one, read its [builder's guide](https://github.com/webxlr8/openvideoeditor-integrations/blob/main/docs/building.md).

## Find and install

Settings → Integrations lists what is installed and, when you open it, the registry's list: reviewed integrations
come first, and you can search and filter by kind (skills, tools, or both). The app asks the registry only when you
open that section, press Refresh or Try again, or open a details page; never at start or in the background. Offline,
the installed integrations are still listed and keep working.

Each integration's details show, before you install:

- who publishes it, its licence and home page, and whether the registry's maintainers reviewed it (names that imitate
  another publisher with lookalike letters, or use the app's own name without review, are not listed);
- its skills and its tools; tools marked "asks every time" ask before each call (uploads, publishing, spending);
- what its tool server may reach: network hosts, and files (none, its own output folder, or any);
- the secrets it needs (API keys) and where to get them;
- whether its tool server can run here: Node.js tool servers need [Node.js](https://nodejs.org); downloads are offered
  per operating system. When the server cannot run, you can still install the skills.

**Install** installs exactly what the details showed. Every file is checked against the registry's pinned hashes;
if anything does not match, or the registry changed while you were reading, nothing is installed.

A tool server is a program from its publisher. It runs as you, with your rights and with the privacy permissions you
gave OpenVideoEditor on macOS (files and folders, screen recording, microphone), outside the editor. Install
integrations you trust, and prefer reviewed ones.

The command line does the same:

```sh
ove integrations list [--registry <address>] [--json]
ove integrations show <id> [--json]
ove integrations install <id>                  # prints the details and the command that confirms them
ove integrations install <id> --yes --sha256 <hash shown> [--skills-only]
ove integrations update <id> [--yes --sha256 <hash shown>]
ove integrations remove <id>
ove integrations off <id> | on <id>
ove integrations secret <id> <ENV_NAME>        # reads the value from standard input
ove integrations connect <id> --agent claude|codex|cursor
ove integrations disconnect <id> --agent claude|codex|cursor
ove integrations registry [--set <address>]
```

## Secrets

Enter an integration's API keys in its details. They are stored in the system keychain (macOS Keychain, Windows
Credential Manager), never in a file, and the app shows only whether each one is set. The tool server receives them
when it starts. On macOS the keychain may ask once whether OpenVideoEditor may read a secret you saved with `ove`
(or the other way round); allow it to use the integration. On Windows, Credential Manager has no per-app access
control: other programs you run can read these secrets.

## Using an integration's tools

In the chat, an integration's tools are offered to the agent you chose (Claude Code, Codex, …), not yet to the
built-in assistant. The first time the agent wants to use one, an **Allow** card shows the tool, the integration and
the call's arguments. Allow applies to the rest of that chat. For reviewed integrations you can turn on **Don't ask**
in Settings → Integrations; tools marked "asks every time" ask anyway.

When a tool saves a file (a song, a voice-over), the agent can import it into your project; only files in that
integration's own output folder can be imported this way.

**Connect** gives an installed agent the tools outside the app too: Claude Code and Codex through their `mcp add`
commands, Cursor through its `mcp.json`. The entry runs `ove integrations serve <id>` and holds no secret. Removing
the integration removes those entries again.

Skills from an integration are labelled "third-party" with the publisher's name. Agents see them only while the
integration is on; agents that can run commands on your computer (over `ove mcp`) see only skills of reviewed
integrations.

Agents never get a tool to install integrations. An agent that can run commands on your computer could still run
`ove integrations install … --yes`; your agent's own approval of its commands is what stops that, so read what it asks
to run.

## Updates, off, removal

When the registry has a newer version, the details offer **Update** with what changed: new network hosts, file
access, secrets and tools. **Turn off** keeps an integration installed but gives its tools and skills to no agent; a tool server that is running
stops within a second.
**Remove** deletes its files, its secrets and the skills it installed (skills you edited are kept as your own), and
takes it out of the agents it was connected to.

If the registry revokes an integration (for example, it misbehaved), the app turns it off the next time it reads the
list and tells you why, with **Remove** offered.

## The registry address

Settings → Integrations → Registry sets another address, for example a company's own registry or a builder's local
one (`http://127.0.0.1:…` or `file://…`). `OVE_INTEGRATIONS_REGISTRY` overrides it. If you had set a skills catalog
in Settings → Skills, its address is used once as the starting value; older catalogs are shown as skill-only
integrations.
