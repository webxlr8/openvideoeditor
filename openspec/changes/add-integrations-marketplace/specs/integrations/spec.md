## Purpose

Integrations let people add services other developers built (skill packs and MCP tool servers) to the editor from a
public registry, with what each one may reach shown before it is installed and its tools allowed by the person.

## ADDED Requirements

### Requirement: Browse the registry
Settings → Integrations SHALL list the integrations in the configured registry with name, publisher, one-line
description, kind (skills, tools or both), whether the registry's maintainers reviewed it, and whether it is installed.
Reviewed integrations SHALL be listed first. The list SHALL be searchable by name, publisher and description.

#### Scenario: Registry listed
- **WHEN** the person opens Settings → Integrations with the default registry and a network connection
- **THEN** the registry's integrations are listed with their name, publisher, kind and reviewed mark, reviewed ones
  first, and the installed ones say so

#### Scenario: Search
- **WHEN** the person types "music" in the search field
- **THEN** only integrations whose name, publisher or description contains "music" stay listed

#### Scenario: Offline
- **WHEN** the registry cannot be reached
- **THEN** the installed integrations are still listed and work, and the page says the registry could not be reached
  and why, with a Try again button

### Requirement: The registry is read only on request
The app SHALL fetch the registry only when the person opens Settings → Integrations, presses Try again, or runs an
`ove integrations` command that needs it. It SHALL NOT contact the registry at startup or in the background.

#### Scenario: Start without contact
- **WHEN** the app starts and the person does not open Settings → Integrations
- **THEN** no request is made to the registry's address

### Requirement: Details and permissions before install
Before installing, the person SHALL see the integration's publisher, version, licence and homepage, the skills it
adds and the tools its server offers, the network hosts and file access it declares, the secrets it needs, how its tool
server starts, which agents get its tools, and whether Node.js is needed. Install SHALL require an explicit
confirmation.

#### Scenario: Details shown
- **WHEN** the person opens an integration whose Node.js tool server reaches `api.example.com` and needs an API key
- **THEN** the details show the host, the key's name and where to get it, the package and version, that the tools reach
  chats with installed agents (not the built-in assistant), that Node.js is needed, and an Install button

#### Scenario: Unreviewed integration
- **WHEN** the person installs an integration the registry's maintainers have not reviewed
- **THEN** the confirmation says it is not reviewed and runs its publisher's code on this computer, and install happens
  only after the person confirms

#### Scenario: Node.js missing
- **WHEN** an integration's tool server needs Node.js and it is not installed
- **THEN** the details say Node.js is needed and where to get it, and Install is offered for the skills only

### Requirement: Verified install of what the person saw
Installing SHALL verify everything it downloads against the registry: the manifest and each skill file by SHA-256, a
Node.js tool server's package file by its SHA-512 integrity, a download by its SHA-256 for this platform. It SHALL install
the version whose manifest the person saw. Nothing SHALL be installed when any check fails, and nothing partial SHALL
be left behind.

#### Scenario: Install a skill pack
- **WHEN** the person installs an integration with two skills whose files match their hashes
- **THEN** both skills appear in the skill store with the integration as their source, and the integration is listed as
  installed

#### Scenario: Tampered file
- **WHEN** a skill file or tool server package does not match its pinned hash
- **THEN** nothing is installed, no files of that integration remain, and the person sees which file failed
  verification

#### Scenario: Changed while shown
- **WHEN** the registry's entry changes between the person opening the details and pressing Install
- **THEN** nothing is installed, and the person is asked to look at the new details first

#### Scenario: Platform not offered
- **WHEN** an integration's tool server has no download for this operating system
- **THEN** the details say so, and Install is not offered for the tool server

### Requirement: Secrets stay in the keychain
Secrets an integration declares SHALL be entered in its details and stored in the operating system's keychain. They
SHALL be given only to that integration's tool server process, as the environment variables it declared, when the
server starts. They SHALL NOT be written to files, logs, the project, other apps' configurations or messages to agents,
and SHALL NOT be shown again after saving.

#### Scenario: Key saved
- **WHEN** the person saves an API key for an integration
- **THEN** the key is in the keychain, the details show it as set (not its value), and the tool server receives it in
  its declared environment variable when a chat starts it

#### Scenario: Missing secret
- **WHEN** a required secret is not set and a chat starts
- **THEN** that integration's tool server is not started, and the chat shows that the integration needs its key, with
  a way to open its details

### Requirement: Tools reach chats and other agents
Each installed, turned-on integration's tool server SHALL be offered to every in-app chat started with an installed
agent, next to the editor's own tools. The person SHALL be able to add it to Claude Code, Codex and Cursor from its
details through Connect, without secrets in those apps' configurations.

#### Scenario: Turned off
- **WHEN** the person turns an integration off
- **THEN** new chats do not get its tools and its skills are not listed to agents, and turning it on again restores
  both without a new download

#### Scenario: Server fails to start
- **WHEN** an integration's tool server exits at start
- **THEN** the chat starts without it, and the chat names the integration and the reason in plain words

### Requirement: The person allows integration tools
The first time in a chat that an agent asks to use an integration's tool, the chat SHALL ask the person, naming the
integration, the tool and the hosts it declares, with Allow for this chat and Refuse. Tools the integration did not
declare SHALL be refused. A per-integration "Don't ask" switch SHALL exist and be off by default.

#### Scenario: Allowed for the chat
- **WHEN** the agent asks to use the music integration's search tool and the person allows it
- **THEN** the call runs, later calls to that tool in the same chat run without asking, and the chat attributes each
  call to the integration

#### Scenario: Refused
- **WHEN** the person refuses
- **THEN** the call does not run, and the agent is told it was refused

#### Scenario: Undeclared tool
- **WHEN** an integration's server offers a tool its manifest does not list and the agent asks to use it
- **THEN** the call is refused without asking the person

### Requirement: Results reach the project through the editor
A tool server SHALL get its own output folder and never the project's folder. In a chat, the editor's media import
SHALL accept files from an installed integration's output folder, so an integration's result becomes part of the
project as one undoable step.

#### Scenario: A track is added
- **WHEN** the agent uses the music integration to fetch a track and then imports it
- **THEN** the track's file is in the integration's output folder, the project gains the track through one revision,
  and Undo removes it

#### Scenario: Import from elsewhere refused
- **WHEN** an agent in the chat tries to import a file outside any integration's output folder
- **THEN** the import is refused as it is today

### Requirement: Updates are visible and confirmed
When the registry has a newer version of an installed integration, Settings → Integrations SHALL offer the update,
showing what changed in its permissions, secrets and tools. It SHALL be installed only after the person accepts it.
Skills the person edited SHALL follow the skill store's rule: kept, with the update offered as a copy.

#### Scenario: Update with a new permission
- **WHEN** the new version also reaches `upload.example.com`
- **THEN** the update offer shows the added host, and the old version keeps working until the person accepts

### Requirement: Revoked integrations are turned off
When the registry lists an installed integration as revoked, the app SHALL turn it off, stop offering its tools to new
chats and connected agents, and tell the person the reason, offering Remove.

#### Scenario: Revoked
- **WHEN** the person opens Settings → Integrations and the index revokes an installed integration
- **THEN** it is turned off, its tools are no longer offered, and the page shows the reason and Remove

### Requirement: Remove leaves nothing behind
Removing an integration SHALL remove its tool server files, its output folder, its secrets from the keychain, the
configuration entries the app added to other agents, and the skills it installed that the person did not edit. Edited
skills SHALL be kept as local skills, and the person SHALL be told which.

#### Scenario: Remove
- **WHEN** the person removes an installed integration whose skills are unedited
- **THEN** its skills, files and secrets are gone, and it is listed as not installed

### Requirement: Command line and agents
`ove integrations` SHALL list, show, install, update, turn off, turn on and remove integrations, with the same checks as
Settings. Install and update SHALL require `--yes` after showing the details. The agent tools SHALL let agents list and
read integrations, and SHALL NOT install, update or remove them.

#### Scenario: Install from the command line
- **WHEN** a person runs `ove integrations install music-library` without `--yes`
- **THEN** the details and permissions are printed with the command to confirm, and nothing is installed

#### Scenario: Agent tries to install
- **WHEN** an agent asks to install an integration
- **THEN** no tool for it exists, and the guide tells the agent to ask the person to install it in Settings

### Requirement: Registry address
The registry address SHALL default to the public registry. It SHALL be changeable in Settings and with an environment
variable, as the skills catalog address is today. It SHALL be HTTPS, except a `file://` path or `http://localhost` for a
builder's local tests. A catalog in the skills catalog's older format SHALL keep working as a source of skills.

#### Scenario: Older catalog
- **WHEN** the address points to a skills catalog in the older format
- **THEN** its skills are listed and install as before, and the page says the address has skills only

#### Scenario: Local registry
- **WHEN** a builder sets the address to `http://localhost:8080/index/v1.json`
- **THEN** the app lists and installs from it with the same checks

#### Scenario: Plain HTTP elsewhere
- **WHEN** the address is `http://example.com/index.json`
- **THEN** the setting is refused with a message that HTTPS is required
