## Purpose

The integration registry is the public, versioned list of integrations the app installs from: the manifest each
integration publishes, the index the app reads, and the checks every submission passes before it is listed.

## ADDED Requirements

### Requirement: Integration manifest
Each integration SHALL be described by one manifest with: id (lowercase letters, digits and hyphens, unique in the
registry), name, version, one-line description, publisher, licence, homepage, the skills it adds (paths), at most one
tool server, the network hosts and file access it declares, and the secrets it needs (environment variable name, label
and where to get it). A manifest SHALL NOT contain secret values.

#### Scenario: Valid manifest
- **WHEN** a manifest has every required field and a skill path that exists in the submission
- **THEN** the registry's check accepts it

#### Scenario: Secret in the manifest
- **WHEN** a manifest or skill file contains something that looks like an API key or token
- **THEN** the check fails and names the file and line

### Requirement: Tool servers are pinned
A tool server SHALL start either from an npm package at an exact version, with the package's integrity hash recorded,
or from a download per operating system (macOS arm64, Windows x64), each with its SHA-256. Version ranges, tags such as
`latest`, and unpinned URLs SHALL be refused.

#### Scenario: Unpinned package
- **WHEN** a manifest names an npm package with the version `^1.2.0`
- **THEN** the check fails and says an exact version is needed

#### Scenario: Integrity mismatch
- **WHEN** the recorded integrity hash differs from the npm registry's for that version
- **THEN** the check fails and shows both values

### Requirement: Licences
An integration's own licence SHALL be an OSI-approved licence named by its SPDX identifier. Skill files and the
manifest are published under that licence.

#### Scenario: Unknown licence
- **WHEN** a manifest's licence is not an SPDX identifier of an OSI-approved licence
- **THEN** the check fails and lists the accepted form

### Requirement: The index
The registry SHALL publish one index file built by its CI from the reviewed manifests: for each integration its
manifest, the SHA-256 of the manifest and of each skill file, whether the maintainers reviewed it, and the commit it was
built from. The index SHALL carry a format version; the app SHALL refuse an index whose format version it does not know
and say that an app update is needed.

#### Scenario: Index built
- **WHEN** a submission is merged
- **THEN** CI rebuilds the index, and the new integration appears in it with its hashes

#### Scenario: Newer format
- **WHEN** the app reads an index with a higher format version than it supports
- **THEN** the app lists nothing new from it and says an update of the app is needed, and installed integrations keep
  working

### Requirement: Submissions are checked and reviewed
A submission SHALL be a pull request to the registry repository that adds or changes one integration. CI SHALL run every
check of this capability on it. A maintainer SHALL review it before merge; an integration whose tool server or
permissions changed SHALL be reviewed again before it is marked reviewed.

#### Scenario: Two integrations in one pull request
- **WHEN** a pull request changes two integrations
- **THEN** the check fails and asks for one pull request per integration

#### Scenario: Permission added in an update
- **WHEN** an update adds a network host to an integration marked reviewed
- **THEN** the index lists the new version as not reviewed until a maintainer reviews it

### Requirement: Builder's guide and template
The registry repository SHALL contain a guide for people who build integrations (manifest reference, how tool servers
receive the project's context, local testing with the app pointed at a local registry, submission steps) and a template
integration with one skill and one tool server that passes every check.

#### Scenario: Template passes
- **WHEN** the template is submitted unchanged except for its id and publisher
- **THEN** every check passes
