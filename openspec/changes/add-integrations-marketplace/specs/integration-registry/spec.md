## Purpose

The integration registry is the public, versioned list of integrations the app installs from: the manifest each
integration publishes, the index the app reads, and the checks every submission passes before it is listed.

## ADDED Requirements

### Requirement: Integration manifest
Each integration SHALL be described by one manifest with an id (lowercase letters, digits and hyphens, unique in the
registry), name, version, one-line description, publisher, licence and homepage. It SHALL also list the skills it adds
(paths), at most one tool server with the tools it offers, the network hosts and file access (none, its own folder, or
any) it declares, and the secrets it needs (environment variable name, label, where to get it). A manifest SHALL NOT
contain secret values.

#### Scenario: Valid manifest
- **WHEN** a manifest has every required field and a skill path that exists in the submission
- **THEN** the registry's check accepts it

#### Scenario: Secret in the submission
- **WHEN** a manifest or skill file contains something that looks like an API key or token
- **THEN** the check fails and names the file and line

### Requirement: Tool servers are pinned and self-contained
A tool server SHALL start either from a Node.js package file at an exact version (on npm's registry or another HTTPS
address), with its address and SHA-512 integrity recorded, or from a download per operating system (macOS arm64,
Windows x64), each with its SHA-256. A Node.js package SHALL have no runtime dependencies (they are bundled) and no
install scripts. Version ranges, tags such as
`latest`, and unpinned addresses SHALL be refused.

#### Scenario: Unpinned package
- **WHEN** a manifest names an npm package with the version `^1.2.0`
- **THEN** the check fails and says an exact version is needed

#### Scenario: Integrity mismatch
- **WHEN** the recorded integrity differs from the package file's SHA-512, or from the npm registry's for that version
- **THEN** the check fails and shows both values

#### Scenario: Dependencies or install scripts
- **WHEN** the package lists runtime dependencies or a `postinstall` script
- **THEN** the check fails and says the server must be bundled and need no install step

### Requirement: Licences and names
An integration's licence SHALL be an OSI-approved licence named by its SPDX identifier; its manifest and skill files are
published under it. A submission SHALL NOT contain the names of the product this editor's specification describes
(the repository's hard rule).

#### Scenario: Unknown licence
- **WHEN** a manifest's licence is not an SPDX identifier of an OSI-approved licence
- **THEN** the check fails and lists the accepted form

### Requirement: The index
The registry SHALL publish one index file that equals a fresh build from the repository. It SHALL carry a format
version, the commit it was built from, and for each integration its manifest, the SHA-256 of the manifest and of each
skill file, and whether it is reviewed. It SHALL also list revoked integrations with a reason. The app SHALL refuse an
index whose format version it does not know and say that an app update is needed.

#### Scenario: Index matches
- **WHEN** a pull request changes an integration but not the index
- **THEN** the check fails and shows the index the change needs

#### Scenario: Newer format
- **WHEN** the app reads an index with a higher format version than it supports
- **THEN** the app lists nothing new from it and says an update of the app is needed, and installed integrations keep
  working

### Requirement: Review is bound to content
An integration SHALL be marked reviewed only while its manifest and every skill file match the hashes a maintainer
reviewed. Any change to its tool server, permissions or skill text SHALL drop the mark until a maintainer reviews it
again. Only maintainers SHALL be able to change the reviewed and revoked lists.

#### Scenario: Skill text changed
- **WHEN** an update changes the wording of a reviewed integration's skill
- **THEN** the index lists the new version as not reviewed

#### Scenario: Permission added
- **WHEN** an update adds a network host to a reviewed integration
- **THEN** the index lists the new version as not reviewed

### Requirement: Submissions are checked safely
A submission SHALL be a pull request that adds or changes one integration. CI SHALL run every check of this capability
on it with read-only rights, never with the repository's write rights.

#### Scenario: Two integrations in one pull request
- **WHEN** a pull request changes two integrations
- **THEN** the check fails and asks for one pull request per integration

### Requirement: Guide, template and policies
The registry repository SHALL contain:
- a guide for builders: the manifest reference, the output-folder contract for results, and testing against a local
  registry;
- a template integration with one skill and one bundled tool server that passes every check;
- a contributor guide with the review checklist and target review time;
- a security policy that says how to report an integration and how revocation works;
- a catalogue in its README generated from the index.

#### Scenario: Template passes
- **WHEN** the template is submitted unchanged except for its id and publisher
- **THEN** every check passes
