# Design: add-project-document

## Context

See proposal.md (Why). Contracts come from docs/spec/document-model.md; requirements from specs/project-document.
This change has no UI; everything is exercised through library APIs, a small test CLI and test harnesses.

## Goals / Non-Goals

**Goals:**
- A document core that cannot lose or corrupt data under crashes, kills, full disks and concurrent processes.
- Fast enough that the GUI can apply an op per user gesture and agents can apply large batches.

**Non-Goals:**
- Multi-user collaboration or sync (not in v1).
- The text projection and 3-way merge (change 3 builds on the op/revision model defined here).

## Decisions

### D1. Crates
`ove-core`: types, ops, invariants, inverse computation, revision records, migrations — pure, no filesystem.
`ove-store`: bundles, library, persistence, locking, recovery. Alternative: one crate — rejected so the core can be
property-tested and fuzzed without I/O and reused by the CLI and agents unchanged.

### D2. Persistence = write-ahead revision log + snapshot
Each batch is committed by writing one revision record `.revs/<rev>.json` (forward ops, inverse ops, parent rev, time,
source, summary) to a temp file, flushing, renaming into place and flushing the directory. Only then is the batch
reported as applied. `project.json` is the canonical snapshot, rewritten atomically (temp file + flush + rename)
at most once per second while edits continue, and always on close. Open = read `project.json`, then replay every
record with `rev` greater than the snapshot's `stateUpdatedAt`, in order.
Why: a 5,000-item snapshot is several MB; rewriting it per gesture would miss the 10 ms budget. The log makes each
commit small and keeps `project.json` always a complete valid document.
Flush primitive: `F_BARRIERFSYNC` on macOS (orders writes so a crash yields old-or-new state, without the cost of
`F_FULLFSYNC`), `FlushFileBuffers` on Windows; `F_FULLFSYNC` on close and before pruning.
Alternatives: full snapshot per batch (too slow at size); SQLite for history (robust, but a second storage format to
recover and the reference contract is `.revs/<rev>.json`); CRDT document (Loro/Automerge: solves collaboration we do
not need, makes the JSON contract indirect).

### D3. rev values
`rev = max(now_ms, previous_rev + 1)`, matching the reference's use of `stateUpdatedAt` in milliseconds while staying
strictly increasing under clock skew or bursts.

### D4. Time representation
Wire format keeps the reference contract (seconds as JSON numbers). Inside the core, times are integer microseconds
(`i64`), converted on read and written with at most 6 decimals, so repeated edits cannot accumulate float drift and
equality checks in merge (change 3) are exact. Frame snapping is the editor's job, not the document's.

### D5. Model types and unknown fields
Typed structs per track/item type with a flattened `extra` map that captures unknown fields and writes them back in
the original key order. A JSON Schema is generated from the types and committed as `docs/spec/project.schema.json`;
CI fails if it drifts. Alternative: untyped JSON everywhere — rejected, invariants and migrations become unreviewable.

### D6. Applying batches
The document is held as persistent shared structures (items in an id-indexed map with `Arc` values). A batch is applied
to a cheap clone; invariants are checked on touched entities plus the global checks (unique ids, contiguous track
order); on success the clone replaces the current document, otherwise it is dropped. Inverse ops are computed from the
before-values during apply. Alternative: apply in place with rollback — rejected, harder to prove all-or-nothing.

### D7. Undo/redo
Session-scoped stacks of revision ids. Undo applies the stored inverse ops as a new batch (source `undo`); redo
re-applies the forward ops (source `redo`). Undo across app restarts is served by revision restore. Alternative:
persistent undo stacks — deferred; the reference does not show cross-session undo.

### D8. Locking
`<bundle>/.lock` held with an OS advisory lock (`flock` on macOS, `LockFileEx` on Windows) for as long as the project is
open for writing, containing pid, process name, start time and host. The OS releases the lock when a process dies,
so stale detection does not depend on pid reuse heuristics. Read-only opens take no lock.

### D9. Library listing
A derived `cache/index.json` (id, name, times, aspect, duration, item count, rev) is written with each snapshot.
Listing reads it; when it is missing or its rev is older than the newest revision record, the full document is
parsed and the index rewritten. Damaged bundles are reported, never fatal to the listing.

### D10. Retention
Revision records are kept for the last 2,000 revisions or 30 days, whichever keeps more; a full snapshot is written to
`.revs/<rev>.snap.json` every 200 revisions so restore never replays more than 200 records. Pruning runs on close.

### D11. Platform specifics
Trash via the platform API (NSFileManager `trashItem`, `IFileOperation` with recycle flag). Network volume detection:
`statfs` without `MNT_LOCAL` on macOS; `GetDriveTypeW == DRIVE_REMOTE` or a UNC path on Windows. Paths are stored as
given and normalised for comparison only (case-insensitive on Windows and on case-insensitive APFS volumes).

## Risks / Trade-offs

- [Snapshot lags the log by up to 1 s; an external tool reading `project.json` may see an older state] → the spec says
  only the app writes it and tools go through the core/CLI; the snapshot is rewritten before any CLI read that bypasses
  the core is possible (CLI uses the core in change 3).
- [Many small files in `.revs/`] → retention + periodic snapshots; measured on a 10,000-revision project.
- [`F_BARRIERFSYNC` does not guarantee durability of the very last batch on power loss] → accepted: the spec requires
  old-or-new state, which ordering guarantees; `F_FULLFSYNC` on close.
- [Antivirus on Windows holding files and failing renames] → retry rename with backoff up to 2 s, then surface an error;
  tested with a file held open by another process.
- [Schema mistakes discovered late] → schema reviewed against docs/spec/document-model.md item table before any code
  depends on it (task 1.1); migrations from day one.

## Migration Plan

First version of the format (`version: 1`). The migration framework and fixtures exist from this change so the first
real migration is routine.

## Implementation notes (deviations decided during apply)

- **Field registry instead of one struct per item type (D5).** Head fields the core reasons about (ids, `trackId`,
  `type`, `startTime`, `endTime`, track `order`) are typed; all other fields live in an ordered field map described
  by a declarative registry (`ove-core/src/schema.rs`). Validation, default omission, the JSON Schema, the schema
  reference document and (in change 3) the projection attribute order and `timeline.d.ts` are all generated from it,
  which keeps one source of truth with less code. Unknown fields keep their original order; known head fields are
  written in a canonical order first.
- **Four ops beyond the reference's ten.** `addMedia`, `updateMedia`, `removeMedia` (registry + media items) and
  `updateProject` (name and project metadata such as `cast`). The reference performs these outside its op list,
  but our rule is that `project.json` changes only through the pipeline (rename, media registration in change 3,
  probe results in change 5).
- **Lock holder info in `.lock.holder`, not `.lock` (D8).** Windows byte-range locks are mandatory, so another
  process could not read holder info inside the locked file. The advisory lock itself is on `.lock` (std
  `File::try_lock`: `flock` on macOS, `LockFileEx` on Windows).
- **Item map is a persistent ordered map** (`imbl::OrdMap`, MPL-2.0 unmodified) so a batch clone is O(1) (D6).
  Measured: in-memory apply on 5,000 items went from 2.2 ms to 72 µs (p50).
- **Prune cut point (D10).** Records are pruned up to the newest periodic snapshot at or before the oldest revision
  retention requires, so every retained revision stays reconstructable; retention may keep up to 199 extra records.
  (Found by the retention test: cutting exactly at the 2,000th record made the oldest retained revision unbuildable.)
- **Snapshot cadence.** The once-per-second `project.json` rewrite runs on the committing thread; on a 2.7 MB
  document it shows as a ~60 ms outlier once per second (p95 unaffected). Moving it to a background writer is a
  follow-up for the GUI (change 7).
- **`ove-doc undo/redo` across processes.** Session undo stacks are per process (D7). The test CLI's `undo` returns
  to the state before the latest revision and `redo` reverts the latest revision if it is an undo; both are restores
  recorded with source `undo`/`redo`.

## Results

Environment: Linux x86_64 dev container (4 vCPU, virtio disk, ext4-on-overlay), Rust 1.97.0, release build for
timings. macOS and Windows numbers come from the CI jobs and the reference machines (pending).

| Check | Result |
|---|---|
| Fixture round trip (every item type; unknown fields at every level) | byte-identical |
| Property test, random document + random batch (10,000 cases; ~40% of batches accepted, the rest rejected across 11 codes) | pass, 2.3 s |
| Property test, `apply(diff(a, b))` both directions; JSON round trip (1,000) | pass |
| Open-after-replay equals in-memory state, 1,000 random batch sequences incl. undo/redo | pass, ~60 s |
| Crash harness (task 4.3), child killed 1,000 times: 760 at failpoints inside record/snapshot/index write, flush, rename, dir-sync; 240 by external SIGKILL at random moments | every reopen = state before or after the last acknowledged batch |
| Faults: disk full (write, flush), permission denied, file busy (rename) | batch rejected with `disk.full` / `permission.denied` / `file.busy`, state intact, no temp files left |
| Second writer (real second process), stale lock after `abort()` | refused naming pid/process/host; takeover detected and logged |
| Open 5,000-item project (2.7 MB `project.json`), p50 of 10 | **116 ms** (budget 200 ms) |
| 1,000 single-op batches incl. durable record write | **p50 0.71 ms, p95 1.73 ms**, max 64 ms (snapshot second) (budget p95 10 ms) |
| Durable record write alone (`fdatasync` + rename + dir fsync) | p50 0.59 ms, p95 3.6 ms |
| 10,000-revision project | commit 0.96 ms each; open with replay 58 ms; rebuild an old revision 55 ms; prune 8,000 records 0.74 s |

| Fuzz, 3 minutes per target locally (libFuzzer, nightly toolchain): `read_json` 1.62 M runs, `apply_batch` 3.06 M runs | no crashes, no panics |

Not yet verified (tasks left open): owner review of `docs/spec/project-schema-v1.md` (1.1); the 30-minute nightly
fuzz runs (2.4, workflow added, short local runs below); every "on both OSes" check (4.1, 4.3, 4.5, 5.1, 5.2, 6.2)
until the macOS/Windows CI jobs have run; SMB-share library refusal on real network volumes (5.1, detection code is
per-OS: `MNT_LOCAL`, `GetDriveTypeW`/UNC, Linux `f_type`); reference-machine performance (6.1).

## Results (Windows 11, owner's machine)

Measured 2026-11-26 on the machine described in add-desktop-shell-and-native-preview design.md (Ryzen 9 5950X,
NVMe SSD, NTFS), Rust 1.97.0 MSVC, release build for timings.

| Check | Result |
|---|---|
| Workspace tests incl. bundle sanitisation (`CON`, `NUL`, `COM1`), locking with real second processes, library listing/rename/duplicate/Trash, `ove-doc` end to end | pass |
| Crash harness (4.3), child killed 1,000 times | every reopen valid; 316 s |
| Open 5,000-item project (2.7 MB), p50 of 10 | **48 ms** (89 ms before mimalloc) (budget 200 ms) |
| 1,000 single-op batches incl. durable record write, p95 over 4 runs | **5.6, 6.4, 7.1, 27 ms** (budget 10 ms; 3 of 4 runs inside) |
| Durable record write alone (`FlushFileBuffers` + rename) | p50 2.9 ms, p95 3.6 ms (Linux 0.59 / 3.6 ms) |
| 10,000-revision project | commit 7.5 ms each; open 38 ms; rebuild an old revision 0.68 s (1.86 s before mimalloc); prune 8,000 records 0.94 s |

Notes: the system allocator made in-memory work several times slower than on Linux; the shipped binaries now use
mimalloc (commit "mimalloc as the global allocator"). The apply p95 is bound by `FlushFileBuffers` and varies run to
run on this disk; the one run over budget had a 480 ms single outlier. Not done here: SMB share (5.1), 30-minute fuzz
(2.4), macOS.

### Nightly Windows failure of `large_project_open_and_apply` (triage, 2026-12-03)

Every Windows nightly since 2026-11-25 failed at `crates/ove-store/tests/perf.rs:109` (apply p95 over 10 ms); macOS
failed once (13.5 ms). The nightly runs on GitHub's hosted runners, not on a reference machine. Numbers from the logs:

| Run (Windows, hosted) | Durable record write alone, p50 / p95 | 1-op apply p50 / p95 | In-memory apply p95 |
|---|---|---|---|
| 45821196649 (11-26) | 42.2 / 75.6 ms | 15.7 / 47.5 ms | 0.13 ms |
| 46141452416 (11-28) | 31.2 / 75.3 ms | 12.0 / 41.7 ms | 0.16 ms |
| 46745322266 (12-01) | 35.2 / 100.0 ms | 15.2 / 66.5 ms | 0.11 ms |
| 47018760550 (12-03) | 33.0 / 63.7 ms | 16.5 / 45.1 ms | 0.10 ms |

Cause: the runner's disk. An apply is one durable record write (`FlushFileBuffers`) plus about 2.5 ms of other work
(in-memory apply under 0.2 ms, the projection written without a flush); one `FlushFileBuffers` alone takes 31-42 ms
(p50) on these runners, against about 3 ms on the reference PC's NVMe (quiet machine; 7-9 ms while other builds run).
`FILE_FLAG_WRITE_THROUGH` instead of the flush is no faster on the reference PC (3.5 against 3.2 ms p50), so there is
no cheaper durable write to switch to. The 10 ms spec budget cannot be met on that runner whatever the code does.

Change (proposed, in its own commit so it can be reverted alone): the test now times the disk's own durable write
next to every apply. On a disk whose durable write p95 is at most 5 ms (reference class) it enforces the spec budget
as before. On a slower disk it prints that the spec budget was not judged and enforces apply p95 <= disk p95 + 10 ms
(our work on top of the disk). With the disk numbers of the same runs, the four hosted runs above would pass. The
spec budget itself is unchanged and still has to be measured on the reference machines (6.1, open). On the reference
PC on 2026-12-03, with two other workers building, the disk measured 9.6-30 ms p95, so the budget was not judged
there either: apply p95 12.5 and 13.7 ms passed the disk rule, and one run during a parallel build of this worktree
failed it (46.5 ms against 30.2 + 10 ms).

Follow-up (2026-12-03, approved by the CTO and CEO reviewers with conditions): when the spec budget is not judged, the
note also goes to the GitHub job summary (`GITHUB_STEP_SUMMARY`), so it shows on the run's page; checked by forcing the
slow-disk path locally. Later the same day the reference PC was quieter: disk durable write p95 4.3 ms, so the spec
budget was judged, and it was met (open p50 47 ms, apply p50 6.0 ms, p95 7.1 ms; one run). Task 6.1 stays open: it
needs repeated runs on a quiet reference PC and the macOS reference machine.

Batch B8a, 2026-12-03 (same machine):

| Check | Result |
|---|---|
| Fuzz, 30 minutes per target (nightly toolchain, `cargo fuzz` with AddressSanitizer, MSVC) | `read_json` 2,074,578 runs, `apply_batch` 5,571,974 runs; no crash, no panic |
| Nightly CI fuzz (run 47018760550) | `read_json`, `apply_batch`, `parse_projection`: 30 minutes each, green |
| Crash harness (4.3), 1,000 kills | every reopen valid; 246 s |
| Sanitisation table, second-writer and stale lock, listing/rename/duplicate/Recycle Bin, `ove-doc` end to end | pass |
| Library on a local folder | accepted |
| Library on the SMB share `\\localhost\H$\…` (`--library` and `OVE_LIBRARY`) | refused: `library.network`, "… is on a network drive. Projects must be on a local drive …" |

On Windows, `cargo fuzz` needs the sanitizer: with `-s none` the link fails (`__start___sancov_cntrs` unresolved).
Run it with the MSVC tools folder (it holds `clang_rt.asan_dynamic-x86_64.dll`) on `PATH`.

### macOS verification (Apple M4, macOS 26.6.2, 2026-12-13)

- Crash harness: 1,116 runs (596 at a failpoint, 404 external kills, 116 completed); every reopened bundle valid.
- Store scenarios (18 tests, two-process locking, library listing, prune with a pinned export) and `ove-doc` pass.
- Performance (6.1, `OVE_PERF_ENFORCE=1 cargo test --release -p ove-store --test perf -- --ignored`), measured on the
  external USB SSD the work was done on: 5,000-item project.json 2.7 MB opens in 25.2 ms (p50); a durable record write
  takes 16.9 ms p50 / 21.8-37.1 ms p95 on this disk (reference disks: at most 5 ms), and a one-op apply 51.2 ms p50 /
  196 ms p95, so the apply budget cannot be judged on this disk; 10,000 revisions: 27.0 ms per commit, open 59.3 ms,
  reconstruct an old revision 2.69 s, prune 565 ms. Task 6.1 stays open for a run on an internal disk.
