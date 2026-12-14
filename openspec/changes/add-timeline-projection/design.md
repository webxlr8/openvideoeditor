# Design: add-timeline-projection

## Context

See proposal.md (Why). Builds on `project-document` (ops, invariants, revisions, restore of any retained revision).
Contracts: docs/spec/document-model.md; requirements: specs/timeline-projection.

## Goals / Non-Goals

**Goals:**
- A merge whose behaviour can be stated as properties and proven by generated tests, not by examples alone.
- A projection format agents read and edit reliably: stable layout, small diffs, precise diagnostics.

**Non-Goals:**
- Executing any code from the projection (scripts are change 4's sandbox).
- Character-level merge of text fields (a text field is one value).

## Decisions

### D1. Parser: oxc, wrapped
Parse with `oxc_parser` in TSX mode, walk the AST into a projection model, and reject every non-literal node with its
span converted to line/column. All oxc usage lives in one module so a version bump touches one file; the oxc version is
pinned exactly. Alternatives: hand-written parser (full control, but JSX edge cases — entities, nested braces, string
escapes — would be re-invented); swc (heavier, slower compile); tree-sitter (good recovery, weaker exactness on
literal values).

### D2. Printer: hand-written, deterministic
Layout: header comment, one `<track>` element per track, one item per line when it fits in 120 columns, otherwise one
attribute per line; attributes in a fixed order per item type (identity, timing, media, content, look, sound, extra
fields sorted by key). Numbers printed as the shortest decimal that round-trips at microsecond precision. Strings
printed quoted when they contain no backslash, quote or newline, otherwise as a braced JSON string. Default-valued
fields omitted. Why: stable layout keeps agent edits and diffs small and makes golden tests meaningful. Alternative:
generic JS code generator — rejected, formatting would change with the generator's version.

### D3. Diff: base → file
The base document is reconstructed from the revision named by the header `rev` (project-document restore path). Both
base and file are normalised (defaults filled, times in microseconds) and compared per item id, per field, and one key
deeper for object fields; arrays compare as whole values. Output: a change set of track changes, item adds, field
sets, field unsets, item removals and aspect change.

### D4. Rebase onto current: the merge rule
For each changed field in the change set, compare base value B, file value F and current value C:
- C == B → take F.
- C == F → nothing to do (already applied; this makes re-applying the same file a no-op).
- otherwise → conflict: F under `prefer file` (default), C under `prefer editor`; reported either way.
Item added in file → added with a new id. Item removed in file: removed if it still exists; if C changed it since base,
it is a conflict — removed under `prefer file`, kept under `prefer editor`. Item edited in file but removed in current:
conflict; re-created with its id under `prefer file`, dropped under `prefer editor`. Track order: treated as one value
per the same rule. Items in a track are positioned by time, so no list-position merge is needed — the main reason
this merge stays simple and provable.
The merged result is applied as one project-document batch, so invariants are enforced and the whole apply is atomic;
an empty change set creates no revision.
Alternatives: CRDT merge (exact for collaboration, but our conflicts are rare and should be visible, not silently
resolved); line-based text 3-way merge (merges formatting, not meaning; breaks on reformatting).

### D5. Properties the test suite proves
Generated base documents B, a random file edit B→F and a random concurrent editor edit B→C:
1. Round trip: `parse(print(D)) == normalise(D)` and `print(parse(print(D))) == print(D)`.
2. Unchanged file: applying `print(B)` onto C yields C exactly and no revision.
3. File-only changes: when C == B, the result equals F.
4. Disjoint edits: when F and C touch disjoint (item, field) pairs, the result contains both edits and nothing else.
5. Conflicts: for every (item, field) changed on both sides to different values, the result holds the policy's value
   and the conflict is reported exactly once.
6. Idempotence: applying the same file twice — second apply is a no-op.
7. Validity: the result always satisfies document invariants, or apply is refused with nothing changed.

### D6. Text-edit apply
Edits are located by exact substring search in the projection printed at the current rev; each must match once; spans
must not overlap; replacements are applied from the end backwards; the result goes through the normal check + apply
with that rev as base. Whole-source replacement skips the edit step.

### D7. Media references
`src` resolution order: header media name → media id → path. Paths are expanded (`~`), resolved relative to the bundle,
canonicalised for comparison, and must exist. New files become media entries with status `awaiting-probe` (change 5
probes them); their media name is the file stem, de-duplicated with a numeric suffix.

### D8. Typings
`timeline.d.ts` is generated from the same type definitions as the document model (one source), so editors and agents
get completions that match what the parser accepts. CI checks it is regenerated.

### D9. CLI
`ove` binary (working name) built with clap; resolves a project by name, id or bundle path through the library; opens
the project through `ove-store` (taking the write lock for `apply`/`undo`); prints JSON on `--json`. If the write lock is
held by another process, the command is refused (exit 1) naming the holder; routing through the running app arrives in
change 8.

## Risks / Trade-offs

- [Field-level merge can produce a combination neither side intended (e.g. new start from file + new end from GUI makes
  a very short clip)] → invariants reject impossible states; verify flags suspicious results; conflicts are reported so
  the agent sees them. Accepted: same behaviour as the reference.
- [oxc API changes between versions] → exact pin, single wrapper module, parser golden corpus catches behaviour changes.
- [Reconstructing old base revisions costs time] → periodic snapshots (project-document D10) cap replay at 200 records;
  base reconstruction is cached per rev for the duration of a session.
- [Agents print, wait long, then apply against a pruned base] → clear refusal message instructing to print again;
  retention keeps ≥ 2,000 revisions.

## Migration Plan

None (new capability). The projection carries a format marker in its header so future layout changes stay readable.

## Implementation notes (decisions made during apply)

- **File shape.** `export default ( <timeline aspect="…"> <track …> items </track> </timeline> );` — the aspect ratio
  lives on the root element (the header is informational), tracks carry `kind` (the reference's `kind`↔`type`), and
  the file is complete TSX so editors type-check it against `timeline.d.ts`. Full rules:
  `docs/spec/projection-format.md`.
- **Merge implementation.** The merge builds the target document from the current one and turns it into ops with
  the document diff, so the result always goes through `apply_batch` (invariants, atomicity, one revision).
- **Already-applied detection.** A new item (or track) in the file that is identical to one the editor gained since
  the base counts as already applied. Without it, re-applying an agent's own file that contains new items would
  duplicate them, breaking D5 property 6.
- **Syntax-error recovery.** oxc stops at a fatal syntax error; to report later problems too ("multiple errors"
  scenario), the item element containing the error is blanked (offsets preserved) and the file re-parsed, up to 50
  times. The recovered tree is used for diagnostics only.
- **`extraFields`.** Unknown fields whose names are not valid JSX attribute names, or collide with projection
  attribute names (`start`, `src`, …), print inside one `extraFields={{…}}` attribute. Found by the golden corpus.
- **Typings accept unknown keys** in known objects (`[key: string]: unknown`) because `check` accepts them with a
  warning; otherwise a file `check` accepts would fail `tsc`.
- **"Gaps on the first video track"** is implemented as the main track: the bottom-most video track (the base layer),
  since the first track in order is the top layer (titles). To be confirmed by the owner.
- **Projection rewrite cadence.** Printing a 5,000-item document takes ~28 ms, so the store rewrites `timeline.tsx` on
  a background writer that coalesces bursts; `flush_projection()` waits for it and `close()` joins it. Commits stay
  within the 10 ms budget (p95 2 ms measured) and the file reflects each revision within one print.
- **Store fix found by the soak:** reconstructing a revision that is exactly a periodic snapshot panicked (empty
  replay range). Fixed and covered by a test.

## Results

Environment: Linux x86_64 dev container (4 vCPU), Rust 1.97.0, release build for timings.

| Check | Result |
|---|---|
| Golden corpus: 4 valid documents print byte-for-byte; 23 invalid projections report the expected code at the expected line:column; every diagnostic code covered | pass |
| `tsc --strict` on the corpus projections against the generated `timeline.d.ts` (TypeScript 5.9.3) | pass (4/4) |
| Round trip `parse(print(D)) == normalise(D)` and print idempotence (10,000 generated documents) | pass |
| Merge properties 2–7 (10,000 cases each); disjoint-edit property exercised with both sides non-empty in ~53% of cases; overlapping-edit generator checks ~2,000 field conflicts per run | pass |
| 23 named spec-scenario tests (stable output, header edits, literal-only, backslash, multiple errors, unknown keys, identity, merge, granularity, conflicts, removal conflicts, base availability, text edits, media refs, placeholders, verify) | pass |
| CLI: every documented example in `docs/cli/timeline.md` runs with its documented exit code; success and refusal paths of every command incl. lock held by another writer | pass |
| Concurrency soak, 60 s: 27,510 GUI batches racing 11,792 print → edit → apply round trips | 0 lost edits, 0 invariant failures, 0 conflicts on disjoint fields |
| Fuzz `parse_projection` (parse + read + merge + validate on arbitrary text), 3 minutes locally: 80 k runs | no crashes, no panics |
| Print a 5,000-item project (790 KB projection) | **28 ms** p50 (budget 100 ms) |
| Check + apply a one-item edit on 5,000 items | **61 ms** p50, 92 ms max (budget 150 ms) |
| 1-op GUI commit with projection following | p50 0.96 ms, p95 2.0 ms |

Not yet verified (tasks left open): owner review of the format document (1.1); byte-identical output and the
property suites on macOS and Windows (2.1, 3.3 — CI jobs added); the nightly 30-minute parser fuzz (3.4, target
added, short local runs below); `~/` paths and Windows drive paths with real files (5.1); the CLI suite on both OSes
(6.1); the 30-minute soak (7.1, nightly job added; 60 s run here); reference-machine performance (7.2).

## Results (Windows 11, owner's machine)

Measured 2026-11-26 on the machine described in add-desktop-shell-and-native-preview design.md, Rust 1.97.0 MSVC,
release build for timings.

| Check | Result |
|---|---|
| Golden corpus byte-for-byte, property suites (round trip, merge), spec scenarios, CLI suite incl. lock-held refusal | pass |
| Print a 5,000-item project (790 KB) | **23 ms** p50 with mimalloc; 122 ms with the system allocator (budget 100 ms) |
| Check + apply a one-item edit on 5,000 items | **51 ms** p50, 57 ms max with mimalloc; 204 ms with the system allocator (budget 150 ms) |

The Windows system heap caused the misses; the shipped binaries now use mimalloc. Not done here: the 30-minute soak
and parser fuzz, drive-letter and `~\` paths with real files beyond the unit tests, macOS.

### macOS verification (Apple M4, macOS 26.6.2, 2026-12-13)

- `cargo test --release -p ove-projection --test perf -- --ignored`: 5,000-item projection 789.6 KB; print p50
  11.96 ms; one-item check + apply p50 23.43 ms (max 24.35 ms). Budgets 100 ms and 150 ms.
- Corpus goldens, the 10,000-case property tests and the CLI suite pass on macOS.
