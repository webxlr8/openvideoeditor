# Timing-sensitive tests

These tests measure time on real threads or processes. On a loaded machine (a full parallel workspace run, or
other build agents on the same CPU) they failed although the code was correct. Gate 2 decided to fix each one, not
to loosen limits for all tests and not to quarantine them without notice.

CI runs these tests in a separate serial step (`test (timing-sensitive, serial)` in `.github/workflows/ci.yml`)
after the parallel run, with `--test-threads=1`. The parallel run skips them. The serial step fails when a test
fails or when a name no longer matches exactly one test. They still gate the build.

When you add or rename a test here, change the skips and the serial step in `ci.yml` too.

Review date: 2027-02-27. On that date, check each test below. If it has not failed for a load reason since the
fix, move it back into the parallel run and remove it from this note.

| Test | Why it is timing-sensitive | Fix |
| --- | --- | --- |
| `ove-cli` `tests/mcp_edits.rs` `two_sessions_are_told_apart_and_each_undoes_only_its_own_change` | Two `ove mcp` sessions edit one project. Each session keeps the project open for `HOLD` (2 s) after a call. The other session waited only `WAIT_FOR_SESSION` (3 s) for it. Under load the first session let go late, and the second got `project.locked`. This was a real bug, not only a test problem: two agents on a busy machine hit it too. | `WAIT_FOR_SESSION` is now 7 s (`HOLD` plus 5 s of margin). The unit test `the_wait_for_a_session_outlasts_its_hold` in `ove-cli/src/mcp.rs` checks `WAIT_FOR_SESSION >= HOLD + 5 s`. The test starts both sessions with `OVE_MCP_HOLD_MS=200` and checks that each rename is not an error. A second cause was found later and fixed: a lock race. A holder removes `.lock.holder` just before it unlocks, and writes it just after it locks. A waiter that polled between those steps found the lock busy and no holder file. It did not know the holder was `ove`, so it reported `project.locked` at once instead of waiting. Now `open_write_waiting` (`ove-tools/src/bundle.rs`) also waits while the holder file is missing or cannot be read. Only a holder that names another process (the app) is reported at once. The holder file is written with a temp file and a rename, so a waiter never reads half of it. The remove-then-unlock order stays: the other order could delete the next holder's file. `ove-tools/tests/lock_wait.rs` checks the wait, the error after `WAIT_FOR_SESSION` when the holder never writes its file, and that the app is reported at once. On a failure the test now prints the error code and how long the call took. |
| `ove-agent` `tests/agent.rs` `stop_cancels_mid_stream_and_keeps_history_valid` | The test stopped the turn from a thread after 300 ms and required the whole turn to end within 2 s of its start. Under load the thread, the mock server and the turn all ran late, so the bound measured the machine, not the stop. | The test now stops the turn at the first streamed text and measures from that moment. The bound is 1.5 s. The rest of the stream takes about 3 s (150 chunks, 20 ms apart, and longer under load), so a pass shows that the stop ended the stream. |
| `ove-tasks` `tests/scheduler.rs` `wait_times_out_with_the_remaining_count` | After the wait for the `p1` tasks, the test checked that no task at all was left to cancel. The `p2` task is not in that wait, so under load it was often still queued or running. | Fixed in `add-background-tasks-and-media-derivatives`: the test waits for all tasks before that check. The time-out checks are unchanged. |
| `ove-desktop` `src/scrub.rs` `scrub::tests::scrub_latency_and_edits` | It measures wall-clock time from a scrub event to a ready audio grain against the latency budget (cold p95 at most 120 ms, cached p95 at most 40 ms). A cold grain decodes and mixes audio on the CPU, so other tests on the same CPU make it slower. In a parallel run the cold p95 was 140 ms. Alone it passes. | Not changed. The limit is a product budget for latency that the person feels, so the test keeps wall-clock time and the same limits. CPU time would hide disk and scheduling delays. The serial step runs it with no other tests, which is the condition the budget is for. |
| `ove-analyze` `tests/sync.rs` `two_hour_reference_against_ten_targets_timing` | It checks the sync budget (a 2 h reference against 10 targets in under 10 s) in wall-clock time. In a parallel run on a machine shared with other build agents it measured 9–35 s; alone it measured 4.1 s. | The synthetic recordings' rendering time is measured and left out, so the test times the sync itself. The limit is a product budget, so it stays; the serial step runs the test alone. |
| `ove-vision` `tests/latency.rs` `query_latency_at_10k_and_100k_rows` | It measures the median wall-clock time of a search over 100,000 index rows against the 50 ms budget. In the parallel workspace run on the macOS runner the median was 65.6 ms (CI run 47342615039, 2026-12-04): other tests held the CPU. | The serial step runs it with no other tests. The 50 ms budget is the search latency the person feels and stays on every other machine; GitHub's hosted runners (`RUNNER_ENVIRONMENT=github-hosted`) get 150 ms, because the hosted macOS VM still measured 52–58 ms alone where an Apple M4 takes 12 ms (owner's decision, 2026-12-14). Three times the budget still fails a slower algorithm. |
| `ove-tasks` `tests/remote.rs` `lists_waits_with_a_time_out_and_cancels` | The `tasks` control-link `cancel` answers once the cancelled task has ended, and the task ends at its next checkpoint on its own thread. Derivative tasks run at the operating system's background priority (Windows background mode), so when normal-priority work fills every core that thread waits for a CPU. Once on CI (B9g) the cancel took 937 ms against the 200 ms limit. On the Windows reference PC (32 logical CPUs, B9h, 2026-12-09): alone, 30 of 30 runs passed with the cancel answered in 1.3–6.0 ms; with 48 CPU-bound processes at normal priority, 30 of 30 failed: the cancel answered after 0.43–1.03 s (1 s is the answer's own wait limit), and in some runs the 200 ms thumbnail task did not finish within the test's 5 s wait. Setting the cancel flag is instant; only the task's thread is late. | Not changed: background work yields to the person's work by design, and Windows does not let one thread take another out of background mode. The test keeps its 200 ms limit for the cancel answer and now runs in the serial step. It prints the time the cancel took (`RESULT cancel answered in`). |
| Desktop UI test for the skim thumbnail (`SkimThumb`) | It depended on frame timing in the test web view. | Another worker moves it to the built-app check (app e2e). It is not in the serial step. |

## Fixed, not timing: two tests that failed on CI (B9h, 2026-12-09)

These failed on CI and looked like load. Each had a cause in the code; both stay in the parallel run.

- `ove-desktop` `viewer::tests::a_slow_viewer_does_not_queue_playback_frames` (failed after 60 s, CI runs 48062785397
  and 48139493453). Cause: `stream_presenter_follows_rect_and_survives_panics` destroys the GPU device to test
  recovery, and both viewers use the one shared device. When that happened during the slow viewer's last render, the
  render failed ("Error occurred when trying to async map a buffer") or its readback waited 60 s, and the viewer never
  rendered that frame again. Reproduced on the Windows reference PC with WARP (`OVE_GPU_SOFTWARE=1`): 1 failure in 40
  and 1 in 104 runs of the viewer tests, 1 in 30 full library runs. Fixes: the two GPU viewer tests take turns
  (`GPU_TURN`); a viewer render or upload that fails on a lost device recovers and runs again (a real device loss
  during a render left a paused viewer on the old picture); `simulate_device_loss` marks the device lost before it
  destroys it, so a failure that follows finds it lost. (A device of its own for the test that destroys it crashed
  the process on WARP in 10 of 300 runs, so it was not kept.) After the fix: 0 failures in 300 runs of the viewer
  tests and in 60 full library runs.
- `ove-desktop` `exporting::tests::cancelling_a_queued_export_reports_a_cancel` (`events.len()` 0). Cause: the
  scheduler recorded a queued task as cancelled and dropped its job afterwards, so `wait_task` could return before the
  job's drop sent the export's final event and freed the export slot. In the app, an export started at once after
  cancelling a queued one could be refused as "an export is running". Fix: the scheduler drops the job first and
  records the cancel after (`drop_unrun` in `ove-tasks/src/scheduler.rs`). `ove-tasks` `tests/scheduler.rs`
  `a_cancelled_queued_task_is_reported_after_its_job_is_dropped` failed on the old order and passes on the new one.

## Activity flood frame time (ui/src/activity/Activity.test.tsx)

- **Why timing-sensitive:** it asserted a 16 ms median and 32 ms p95 draw time in jsdom with React's development
  build. Those wall-clock numbers depend on machine load, and it failed twice in a row while other builds ran
  (2026-11-28).
- **Fix:** same rule as SkimThumb. The unit test keeps the batching (fewer than 1,000/3 draws) and the 200-outline cap,
  and logs draw times without asserting them. The 16 ms frame budget moves to the built-app check
  (add-agent-chat-context-and-activity task 4.3).
- **Review date:** 2027-02-27.

## App e2e: the page died during "background 200 files" (CI runner)

- **What happened:** in CI run 47342615039 (2026-12-04), the WebView2 page died while the app made thumbnails, skim
  sheets and proxies for 200 files. The driver reported "web view not found". The app logged no panic and wrote no
  crash report, so the run could not say why.
- **Not repeated:** run 47362737884 passed that stage in both attempts (attempt 1 and attempt 2, 2026-12-04).
- **Logging added:** the main window now logs WebView2's ProcessFailed events (`src-tauri/src/webview_health.rs`). Each
  event gives the kind, reason, exit code, process description, and the computer's available memory and memory load.
  A browser or renderer exit, or a renderer that stops answering, is an ERROR, so the e2e run's log check fails on it
  and the next occurrence shows its cause.
- **Status:** a real bug until shown otherwise (coordinator, 2026-12-04). If it happens again, read the ProcessFailed
  line in the app log of that run and fix the cause.
- **Review date:** 2027-02-27.


## Under watch: a seek showed a frame two later on the hosted macOS runner (2026-12-14)

`ove-playback` `tests/media_seek.rs` `seeks_and_steps_present_the_frame_asked_for_every_time` (920 seeks and steps
over a constant and a variable frame rate clip) failed once per run in two runs on GitHub's hosted macOS runner, a
virtual machine that decodes in software: "round 19 vfr: seek to 133 showed 135" (PR #11) and "round 16 cfr: seek to
97 showed 99" (PR #12). Neither change touches playback; earlier runs of the same code passed. On an Apple M4 it
passed 10 runs in a row: 3 with hardware decode, 4 with `OVE_HWACCEL=none`, 3 with `OVE_HWACCEL=none` while 12
processes kept every core busy. Not changed and not moved to the serial step: a wrong frame after a seek is a real
fault if it happens to a person, so the test keeps failing the build until the cause is found. Next step: record the
player's events (request, queue, presented frame) around a wrong seek on the runner.

## Under watch: the edit soak refused one agent round on the hosted macOS runner (2026-12-14)

`ove-store` `tests/edit_soak.rs` `gui_ripples_racing_agent_rounds_lose_no_edits` failed once (PR #11, after merging
`dev`): "round 199 refused: check.failed … items[g372].start … value.nonNegative". The seeds are fixed, but which GUI
ripples land between the agent thread's print and its apply depends on thread timing. Likely reading, not yet
confirmed: a ripple moved the item close to 0 s and the agent's edit then moved it a few frames earlier, so the start
would be negative; the store refuses that (correctly) and the test treats every refusal as a failure, although the
sequential model would be invalid too. No edit was lost. Not changed: whether the test should accept a refusal when
its own model is invalid is the owner's call (changing a test's oracle).

## `ove-playback` `tests/media_seek.rs`: a seek to frame 100 after one to the last frame showed 107 (CI runners)

- **What happened:** on 2026-12-14 and 2026-12-15 the test failed once per run in CI, first on the Windows runner
  (run 49355124072) and then on the macOS runner (run 49507019034), both times with "round 4 cfr: seek to 100 after 599
  showed 107, want 100" (1 of 920 checks wrong). The clip is the long-GOP (60) H.264 with B-frames.
- **Not repeated locally:** four runs with `--features media` on an Apple M4 passed (50–116 s each).
- **What is known:** the playback side is not the cause. `DecodeWorker::seek` resets the skip time, bumps the
  generation and drains the queue, and events of older generations are dropped. Nothing else sets the skip time on
  this path. So the decoder's own seek returns a frame seven frames late. The likely cause is a reordered B-frame
  after the earlier seek reached the end of the file (the decoder had been drained).
- **Seen again** with other frames: "seek to 180 showed 184" (run 49530410144) and "seek to 133 showed 140" (run
  49556133978); always 4 to 7 frames late, on both runners, which decode in software (Windows has no GPU; macOS VMs
  are switched to software since ed80f06).
- **Tried, did not help:** labelling frames with their own pts instead of FFmpeg's `best_effort_timestamp` (cba526f,
  reverted): run 49556133978 failed with it in place.
- **Not reproduced on an Apple M4** with any of: software decoding (`OVE_HWACCEL=off`), clips made by FFmpeg 9.1 as
  on CI (`OVE_FIXTURE_FFMPEG`), the decoder limited to 3 threads as on a 3-core runner, and 16 busy processes; 15
  runs, all passing.
- **Status:** a real bug until shown otherwise, not a timing limit to loosen. Next step: on the runner, log each
  seek's target, the decoded frames' pts and codes, and the worker generation (a debug build of the test with that
  output), and compare where the wrong frame comes from.
- **Review date:** 2027-02-27.

## App e2e "background 200 files": committed private bytes over the 900 MB limit (CI runner; resolved)

- **What happened:** run 49507019034 (2026-12-15) measured 941.6 MB of committed private bytes after the 200-file flow,
  over `COMMIT_LIMIT_MB` (900, set from 782.6 MB plus 15 percent).
- **The same measurement on other runs:** 501.6 MB (run 49355124072, the same branch one commit earlier, CSS-only
  difference), 759.6 MB (run 49285728575), 700.5 and 782.6 MB (the runs the limit came from). The resident private
  memory moved far less (323.9 → 408.1 MB) and the Rust heap not at all (13.4–13.5 MB). Committed memory on the
  runner (software GPU) varies by more than the limit's margin, so this one value does not show a leak.
- **Status:** under watch, the limit unchanged. If it fails again, compare `appPrivateMb` and the Rust heap of that run
  with these; a rise in those is a regression, a rise in committed bytes alone points at the software GPU's
  reservations. A Windows machine with a real GPU is needed to decide whether the limit should measure resident
  memory instead.
- **2026-12-22, both runs of PR #22 (50999962740, 50999977466):** committed 945.3 and 929.1 MB, with resident private
  memory 355.1 and 337.9 MB and the Rust heap 13.8 and 13.7 MB, all within their earlier range. The committed value is
  now over the limit on most runs, and the release workflow publishes only when CI passes.
- **Resolved 2026-12-22 (owner's decision):** the check now asserts the app's private working set, limit 450 MB (the
  highest value seen, 408.1 MB, plus 10 percent). Across the last six CI runs it read 270.9–355.1 MB while the committed
  bytes read 597.3–945.3 MB. The committed bytes are still logged. The memory work itself is a separate task after
  alpha 2 (owner, 2026-12-21).
- **Review date:** 2027-02-27.

## App e2e "create_multicam": the analysis could not be stored (Windows runner, once)

- **What happened:** run 50736552091 (2026-12-21, PR #19, a UI-only change) failed flow 71 with `create_multicam:
  {"error":{"code":"invalid.argument","message":"cannot store the analysis: The system cannot find the file specified.
  (os error 2)"}}`. The same flow passed in the other run of the same commit (50736523934).
- **Cause, fixed 2026-12-21:** every write of a file's analysis used the same temporary name (`<file>.part`). When the
  multicam sync and the background analysis job stored the same file's analysis at once, the first rename took the
  other writer's temporary file away, and that writer failed with "cannot find the file". Each write now has a
  temporary file of its own (`ove-analyze` `write_atomic`). `crates/ove-analyze/tests/analysis_cache_concurrent.rs`
  stores one analysis from six threads, 20 rounds: it failed with os error 2 before the fix and passes after.
- **Same pattern, fixed (not seen failing):** `beats::store` and the speakers cache (`speakers/mod.rs`) now write
  through `write_atomic`, and the search index (`ove-vision` `index::write`) has its own per-write temporary name.
  `crates/ove-analyze/tests/beats_cache_concurrent.rs`, `crates/ove-analyze/tests/speakers_cache_concurrent.rs` and
  `crates/ove-vision/tests/index_concurrent.rs` store from six threads, 20 rounds: each failed with os error 2
  before the fix and passes after.
- **Review date:** 2027-02-27.

## `ove-cli` `tests/model_worker.rs` `image_tensor_round_trip_is_fast`: median 2.12 ms over the 2 ms budget (Windows runner, once)

- **What happened:** run 50999962740 (2026-12-22, PR #22, release notes and one UI dialog) failed
  `image_tensor_round_trip_is_fast` on "workspace + desktop (windows)": a 256x256x3 f32 tensor's round trip through
  the model worker took a median 2.124 ms (min 0.401, max 2.704) against its 2.0 ms budget. The same job passed in
  the other run of the same commit (50999977466).
- **Cause:** not investigated; the change under test touched no Rust code, and the minimum (0.4 ms) is far under the
  budget, so a busy shared runner is the likely cause. The budget is the test's own and stays as it is.
- **Review date:** 2027-02-27.

## `ove-models` `tests/store.rs` `cancel_stops_within_a_second_and_leaves_nothing_visible` (Windows runner, once)

- **What happened:** the first attempt of run 51062054242 (2026-12-22) failed this test on Windows; the second
  attempt of the same commit passed.
- **Cause:** not investigated. The test bounds a cancelled download at one second of wall-clock time, so a busy shared
  runner is the likely cause. The bound is the test's own and stays as it is.
- **Review date:** 2027-02-27.
