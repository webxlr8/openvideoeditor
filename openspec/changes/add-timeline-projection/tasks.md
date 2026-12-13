# Tasks: add-timeline-projection

## 1. Projection format

- [ ] 1.1 Write `docs/spec/projection-format.md`: header layout, element and attribute order per item type, number and
      string printing rules, default omission, literal grammar, diagnostic codes; verify every rule in
      docs/spec/document-model.md (Projection rules) maps to a section, reviewed by the owner.
- [x] 1.2 Build the golden corpus: hand-written documents for every track and item type with their expected
      projections, plus invalid projections with expected diagnostics; verify the corpus covers each diagnostic code.

## 2. Printer and typings

- [x] 2.1a (Windows) Implement the printer (header, tracks, items, attribute order, number/string rules, default
      omission); verify golden tests pass byte-for-byte on macOS and Windows.
      Done (Windows): golden corpus byte-for-byte (design.md "Results (Windows 11, owner's machine)"); `cargo test -p
      ove-projection` run again on 2026-12-04 (batch B9c).
- [x] 2.1b (macOS) Implement the printer (header, tracks, items, attribute order, number/string rules, default
      omission); verify golden tests pass byte-for-byte on macOS and Windows.
      Done (macOS, 2026-12-13): `cargo test -p ove-projection --test corpus` passes byte for byte on macOS.
- [x] 2.2 Generate `timeline.d.ts` from the document type definitions with a CI drift check; verify the corpus
      projections type-check against it with the TypeScript compiler.
- [x] 2.3 Rewrite the projection after every revision in `ove-store`; verify a test applying batches from different
      sources sees the header `rev` follow each new revision.

## 3. Parser and checker

- [x] 3.1 Implement the oxc-based parser into the projection model with literal-only enforcement and line/column
      diagnostics; verify all invalid-corpus cases report the expected code at the expected position.
- [x] 3.2 Implement unknown-attribute round trip and unknown-key-in-object warnings; verify with corpus cases.
- [x] 3.3a (Windows) Property test round trip (10,000 generated documents): `parse(print(D)) == normalise(D)` and print
      idempotence; verify passes on both OSes.
      Done (Windows): property suites pass (design.md "Results (Windows 11, owner's machine)"); run again with full case
      counts on 2026-12-04 (batch B9c).
- [x] 3.3b (macOS) Property test round trip (10,000 generated documents): `parse(print(D)) == normalise(D)` and print
      idempotence; verify passes on both OSes.
      Done (macOS, 2026-12-13): `cargo test --release -p ove-projection --test properties` passes on macOS (6 property
      tests).
- [ ] 3.4 Fuzz the parser (nightly, 30 min); verify no panics and every input yields a result or diagnostics.

## 4. Merge and apply

- [x] 4.1 Implement base reconstruction, normalised diff (field level, objects one key deeper, arrays whole) and the
      change set; verify unit tests per change kind.
- [x] 4.2 Implement the rebase rule, conflict policies and reporting, removal and re-creation cases; verify every
      scenario in specs/timeline-projection (merge, granularity, conflict policy) as a named test.
- [x] 4.3 Implement merge properties 2–7 from design.md D5 as property tests (10,000 cases each); verify all pass.
- [x] 4.4 Apply the merged result as one batch; empty change set creates no revision; base revision availability
      checks; verify pruned/missing/newer rev refusals and the no-op scenarios.
- [x] 4.5 Implement text-edit apply and whole-source apply; verify ambiguous, overlapping, deleting and inserting edits.

## 5. Media references, placeholders, verify

- [ ] 5.1 Implement `src` resolution and new-path registration (`awaiting-probe`, de-duplicated names); verify the media
      reference scenarios with real files on both OSes, including `~/` and `..` paths and Windows drive paths.
- [x] 5.2 Implement pending placeholders (create, count, fill keeping id); verify the fill scenario.
- [x] 5.3 Implement the lint registry and the five structural lints; verify one positive and one negative test per lint
      and the clean/pending verify scenarios.

## 6. CLI

- [x] 6.1a (Windows) Implement `ove source print|check|apply`, `verify`, `history`, `undo [rev]` with project
      resolution, `--json`, exit codes and lock-held refusal; verify a CLI integration test suite runs each command's
      success and refusal paths on both OSes.
      Done (Windows): the CLI suite including the lock-held refusal passes (design.md "Results (Windows 11, owner's
      machine)").
- [x] 6.1b (macOS) Implement `ove source print|check|apply`, `verify`, `history`, `undo [rev]` with project resolution,
      `--json`, exit codes and lock-held refusal; verify a CLI integration test suite runs each command's success and
      refusal paths on both OSes.
      Done (macOS, 2026-12-13): the `ove source` CLI suite in `cargo test -p ove-cli --features media` passes on macOS.
- [x] 6.2 Document the commands in `docs/cli/` (usage, JSON shapes, exit codes); verify the docs' examples are executed
      by the integration tests.

## 7. Integration checks

- [x] 7.1 Concurrency soak: one process applies random GUI-style batches while another prints, edits and applies
      projections for 30 minutes; verify zero lost edits (checked against an oracle model) and zero invariant failures.
      Done (macOS, 2026-12-13): `OVE_SOAK_SECS=1800 cargo test --release -p ove-store --test projection
      concurrency_soak`: 30 minutes, 27,260 GUI batches and 27,083 projection round trips (all applied), 0 lost edits,
      0 invariant failures, on the M4.
- [x] 7.2a (Windows) Performance: 5,000-item print ≤ 100 ms and one-item check + apply ≤ 150 ms on both reference
      machines; record numbers in design.md Results.
      Done (Windows reference machine): print 23 ms p50, check + apply 51 ms p50 (57 ms max) with mimalloc (design.md
      "Results (Windows 11, owner's machine)").
- [x] 7.2b (macOS) Performance: 5,000-item print ≤ 100 ms and one-item check + apply ≤ 150 ms on both reference
      machines; record numbers in design.md Results.
      Done (macOS, 2026-12-13): 5,000-item projection (789.6 KB): print p50 12.0 ms (budget 100 ms); one-item check +
      apply p50 23.4 ms, max 24.3 ms (budget 150 ms), on an Apple M4.
