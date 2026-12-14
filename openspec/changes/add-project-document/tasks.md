# Tasks: add-project-document

## 1. Schema and model types

- [ ] 1.1 Write `docs/spec/project-schema-v1.md`: every track and item field with type, unit, range, default and
      required flag, checked line by line against docs/spec/document-model.md; owner review; verify every item type
      in the document-model table is covered.
- [x] 1.2 Implement model types in `ove-core` (tracks, all item types, media entries, project) with flattened unknown
      fields and microsecond time conversion; verify round-trip tests: hand-written fixtures for every item type, and
      a fixture with unknown fields at every level, serialise back byte-identical in key order.
- [x] 1.3 Generate and commit `docs/spec/project.schema.json`; add CI drift check; verify a deliberately changed field
      fails CI.

## 2. Operations, invariants, inverses

- [x] 2.1 Implement the 10 op kinds with validation and before-value capture; verify unit tests per op covering success
      and each rejection reason.
- [x] 2.2 Implement the invariant checker (unique ids, track/media references, time ranges, finite non-negative values,
      contiguous track order, known enums) with named invariant codes; verify one failing test per invariant code.
- [x] 2.3 Implement batch apply (all-or-nothing on a shared clone) and inverse computation; verify property tests
      (10,000 cases): random valid document + random batch → either rejected with the document unchanged, or applied
      with invariants holding and `apply(inverse(batch))` restoring the original exactly.
- [x] 2.4 Fuzz the JSON reader and batch apply (`cargo fuzz`, 30 min per target in CI nightly); verify no panics,
      only structured errors.
      Verified: the nightly job (run 47018760550, 2026-12-03) fuzzed `read_json` and `apply_batch` for 30 minutes
      each, green; and on Windows (2026-12-03, libFuzzer with AddressSanitizer, 30 minutes each): `read_json` 2,074,578
      runs, `apply_batch` 5,571,974 runs, no crash. Results in design.md, Results (Windows 11, owner's machine).

## 3. Revisions and undo

- [x] 3.1 Implement revision records, monotonic rev (`max(now, prev+1)`), source and summary; verify tests with a
      frozen and a backwards-moving clock.
- [x] 3.2 Implement undo/redo stacks and restore-to-revision (as new revisions); verify scenario tests from the spec,
      including "undo an agent edit" with a 40-op batch and redo clearing after a new batch.
- [x] 3.3 Implement migrations framework with pre-migration copy and read-only open for newer versions; verify with a
      synthetic v0→v1 migration fixture and a v99 document.

## 4. Persistence, recovery and locking (`ove-store`)

- [x] 4.1a (Windows) Implement bundle create/open/close with folder sanitisation and collision suffixes; verify table tests for
      the sanitisation rules (including Windows reserved names `CON`, `NUL`, `COM1`, which get a suffix) on both OSes.
      Verified (2026-12-03): `bundle::tests::sanitisation_table` (`CON`, `NUL`, `COM1` get a suffix) passes on Windows.
- [x] 4.1b (macOS) Implement bundle create/open/close with folder sanitisation and collision suffixes; verify table tests for
      the sanitisation rules (including Windows reserved names `CON`, `NUL`, `COM1`, which get a suffix) on both OSes.
      Done (macOS, 2026-12-13): the sanitisation table and bundle tests pass in `cargo test -p ove-store` on macOS.
- [x] 4.2 Implement the write-ahead revision log, atomic snapshot writer (≤ 1/s, always on close), replay on open,
      retention and periodic snapshots; verify open-after-replay equals in-memory state for 1,000 random batch
      sequences.
- [x] 4.3a (Windows) Build the crash harness: a child process applies random batches and is killed at random points (including
      inside write/flush/rename via failpoints) 1,000 times per OS; verify every reopen yields a valid document equal
      to the state before or after the last acknowledged batch.
      Verified (2026-12-03): `kill_at_random_points_never_corrupts`, 1,000 kills on Windows, 246 s.
- [x] 4.3b (macOS) Build the crash harness: a child process applies random batches and is killed at random points (including
      inside write/flush/rename via failpoints) 1,000 times per OS; verify every reopen yields a valid document equal
      to the state before or after the last acknowledged batch.
      Done (macOS, 2026-12-13): `OVE_CRASH_RUNS=1000 cargo test --release -p ove-store --test crash`: 1,116 runs (596
      killed at a failpoint, 404 killed from outside, 116 completed), every reopened bundle valid, on an APFS volume
      over USB.
- [x] 4.4 Add disk-full, permission-denied and file-held-by-another-process (Windows) tests via an I/O fault layer;
      verify the batch is rejected with the right error code and the previous state is intact.
- [x] 4.5a (Windows) Implement OS advisory locking with holder info and stale takeover; verify second-writer and stale-lock
      scenarios with two real processes on both OSes.
      Verified (2026-12-03): `second_writer_process_and_stale_lock` with two real processes on Windows.
- [x] 4.5b (macOS) Implement OS advisory locking with holder info and stale takeover; verify second-writer and stale-lock
      scenarios with two real processes on both OSes.
      Done (macOS, 2026-12-13): `cargo test -p ove-store --test store` (second writer, stale lock with two real
      processes) passes on macOS.

## 5. Library and media registry

- [x] 5.1a (Windows) Implement library location (defaults, setting, env var override, network-volume refusal); verify on both OSes
      with a local folder and an SMB share.
      Verified (2026-12-03): a local folder is accepted; the SMB share `\\localhost\H$\…` is refused with
      `library.network` through `--library` and `OVE_LIBRARY`. Results in design.md, Results (Windows 11, owner's machine).
- [ ] 5.1b (macOS) Implement library location (defaults, setting, env var override, network-volume refusal); verify on both OSes
      with a local folder and an SMB share.
- [x] 5.2a (Windows) Implement listing via `cache/index.json` with fallback parse and damaged-bundle reporting, rename,
      duplicate and move to Trash/Recycle Bin; verify each library scenario on both OSes.
      Verified (2026-12-03): `library_listing_rename_duplicate_trash` (Recycle Bin) passes on Windows.
- [x] 5.2b (macOS) Implement listing via `cache/index.json` with fallback parse and damaged-bundle reporting, rename,
      duplicate and move to Trash/Recycle Bin; verify each library scenario on both OSes.
      Done (macOS, 2026-12-13): listing, rename, duplicate and move to the Trash pass in `cargo test -p ove-store
      --test store` on macOS.
- [x] 5.3 Implement media registry status on open (online, offline, changed by size/mtime) without modifying the
      document; verify the missing-media scenario.

## 6. Integration checks

- [ ] 6.1 Run the performance suite (5,000-item open ≤ 200 ms; 1,000 single-op batches p95 ≤ 10 ms; 10,000-revision
      project open and prune times) on both reference machines; record numbers in design.md Results.
- [x] 6.2a (Windows) Provide `ove-doc` test CLI (create, list, apply-ops-json, history, undo, redo, restore) used by later changes'
      tests; verify an end-to-end script exercising every command passes on both OSes in CI.
      Verified (2026-12-03): `every_command_end_to_end` passes on Windows, locally and in CI run 47060640443.
- [x] 6.2b (macOS) Provide `ove-doc` test CLI (create, list, apply-ops-json, history, undo, redo, restore) used by later changes'
      tests; verify an end-to-end script exercising every command passes on both OSes in CI.
      Done (macOS, 2026-12-13): `cargo test -p ove-store --test ove_doc_cli` passes on macOS.
