## Purpose

Integrations let people add services other developers built (skill packs and MCP tool servers) to the editor from a
public registry, with what each one may reach shown before it is installed.

## ADDED Requirements

### Requirement: Browse the registry
Settings → Integrations SHALL list the integrations in the configured registry with name, publisher, one-line
description, kind (skills, tools or both), whether the registry's maintainers reviewed it, and whether it is installed.
The list SHALL be searchable by name, publisher and description.

#### Scenario: Registry listed
- **WHEN** the person opens Settings → Integrations with the default registry and a network connection
- **THEN** the registry's integrations are listed with their name, publisher, kind and reviewed mark, and the installed
  ones say so

#### Scenario: Search
- **WHEN** the person types "music" in the search field
- **THEN** only integrations whose name, publisher or description contains "music" stay listed

#### Scenario: Offline
- **WHEN** the registry cannot be reached
- **THEN** the installed integrations are still listed and work, and the page says the registry could not be reached
  and why, with a Try again button

### Requirement: Details and permissions before install
Before installing, the person SHALL see the integration's details: publisher, version, licence, homepage, the skills it
adds, the tools its server offers, the network hosts and file access it declares, the secrets it needs, and how its tool
server starts (package and version, or download). Install SHALL require an explicit confirmation.

#### Scenario: Details shown
- **WHEN** the person opens an integration with a tool server that reaches `api.example.com` and needs an API key
- **THEN** the details show the host, the key's name and where to get it, the server's package and version, and an
  Install button

#### Scenario: Unreviewed integration
- **WHEN** the person installs an integration the registry's maintainers have not reviewed
- **THEN** the confirmation says it is not reviewed and runs code from its publisher on this computer, and install
  happens only after the person confirms

### Requirement: Verified install
Installing SHALL verify everything it downloads against the registry: the manifest and each skill file by SHA-256, an
npm package by its pinned version and integrity hash, a download by its SHA-256 for this platform. Nothing SHALL be
installed when any check fails, and nothing partial SHALL be left behind.

#### Scenario: Install a skill pack
- **WHEN** the person installs an integration with two skills whose files match their hashes
- **THEN** both skills appear in the skill store with the integration as their source, and the integration is listed as
  installed

#### Scenario: Tampered file
- **WHEN** a skill file or tool server download does not match its pinned hash
- **THEN** nothing is installed, no files of that integration remain, and the person sees which file failed
  verification

#### Scenario: Platform not offered
- **WHEN** an integration's tool server has no download for this operating system
- **THEN** the details say so and Install is not offered for the tool server

### Requirement: Secrets stay in the keychain
Secrets an integration declares SHALL be entered in its details, stored in the operating system's keychain, and given
only to that integration's tool server process as the environment variables it declared. They SHALL NOT be written to
files, logs, the project or the registry, and SHALL NOT be shown again after saving.

#### Scenario: Key saved
- **WHEN** the person saves an API key for an integration
- **THEN** the key is in the keychain, the details show it as set (not its value), and the tool server receives it in
  its declared environment variable when an agent session starts it

#### Scenario: Missing secret
- **WHEN** a required secret is not set and an agent session starts
- **THEN** that integration's tool server is not started, and the chat shows that the integration needs its key, with
  a way to open its details

### Requirement: Tools reach agents
Each installed, turned-on integration's tool server SHALL be offered to every in-app chat session started with an
installed agent, alongside the editor's own tools, under the integration's id. The person SHALL also be able to add it
to Claude Code, Codex and Cursor from its details, through the existing Connect flow.

#### Scenario: Chat uses an integration tool
- **WHEN** a music integration is installed and on, and the person asks the chat to find a track
- **THEN** the agent can call the integration's search tool, and the chat shows the call as the integration's

#### Scenario: Turned off
- **WHEN** the person turns an integration off
- **THEN** new chat sessions do not get its tools and its skills are not listed to agents, and turning it on again
  restores both without a new download

#### Scenario: Server fails to start
- **WHEN** an integration's tool server exits at start
- **THEN** the chat session starts without it, and the chat names the integration and the reason in plain words

### Requirement: Updates are visible and confirmed
When the registry has a newer version of an installed integration, Settings → Integrations SHALL offer the update with
what changed in its permissions, secrets and tools. It SHALL be installed only after the person accepts it. Skills the
person edited SHALL follow the skill store's rule: kept, with the update offered as a copy.

#### Scenario: Update with a new permission
- **WHEN** the new version also reaches `upload.example.com`
- **THEN** the update offer shows the added host, and the old version keeps working until the person accepts

### Requirement: Remove leaves nothing behind
Removing an integration SHALL remove its tool server files, its secrets from the keychain, its configuration entries
the app added to other agents, and the skills it installed that the person did not edit. Edited skills SHALL be kept
as local skills, and the person SHALL be told which.

#### Scenario: Remove
- **WHEN** the person removes an installed integration whose skills are unedited
- **THEN** its skills, files and secrets are gone, and it is listed as not installed

### Requirement: Command line and agents
`ove integrations` SHALL list, show, install, update, turn off, turn on and remove integrations, with the same checks as
Settings; install and update SHALL require `--yes` after showing the details. The agent tools SHALL let agents list and
read integrations but SHALL NOT install, update or remove them.

#### Scenario: Install from the command line
- **WHEN** a person runs `ove integrations install music-library` without `--yes`
- **THEN** the details and permissions are printed with the command to confirm, and nothing is installed

#### Scenario: Agent tries to install
- **WHEN** an agent asks to install an integration
- **THEN** no tool for it exists, and the guide tells the agent to ask the person to install it in Settings

### Requirement: Registry address
The registry address SHALL default to the public registry and SHALL be changeable in Settings and with an environment
variable, as the skills catalog address is today. A catalog in the skills catalog's older format SHALL keep working as a
source of skills.

#### Scenario: Older catalog
- **WHEN** the address points to a skills catalog in the older format
- **THEN** its skills are listed and install as before, and the page says the address has skills only
