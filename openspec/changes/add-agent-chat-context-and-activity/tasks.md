# Tasks: add-agent-chat-context-and-activity

## 1. Mentions

- [x] 1.1 Build the @ popover (media, items, selected range; tabs All, Video, Image, Audio). Verify with Vitest tests of
      the popover filtering and keyboard selection.
- [x] 1.2 Resolve mentions at send time to excerpts: item lines with `rev`, range lines (capped at 40), media rows, and
      images downscaled and limited to 5. Store them in the chat log as structured records. Verify:
      - unit tests of excerpt building;
      - a chat-log round-trip test;
      - the too-many-images notice.
- [x] 1.3 Verify with an agent test using a mock model: a turn with an item mention edits it with no print call, and an
      edit after a concurrent GUI move merges. Document mentions in the in-app help.

## 2. Panel hand-off and `/` menu

- [x] 2.1 Add `askAssistant` and the prepared requests in Captions, Audio, Media and Effects, with our own strings.
      Verify with a UI test per panel: the draft and mention appear, and nothing is sent.
- [x] 2.2 Add the `/` menu over skills and templates, with a skill chip and template intake. Verify:
      - a UI test of filtering and the no-match path;
      - an agent test that the turn reads the chosen skill first.

## 3. Reasoning display

- [x] 3.1 Buffer reasoning deltas per animation frame and render them in a collapsible block with elapsed time. Verify:
      - a UI test of expand and collapse;
      - a frame-time measurement while streaming at 200 tokens/s, under 16 ms per frame. Record in Results.

## 4. Live activity

- [x] 4.1 Emit `agentActivity` from the in-app tool layer (line ranges mapped to ids, `look` mapped to ranges, receipts
      mapped to changes). Verify with unit tests of the mapping.
- [x] 4.2 Emit change events for control-link applies, and add the optional `notify` method for external reads, called
      by `ove` read commands. Verify with an integration test: an MCP read and apply produce read and change events.
- [x] 4.3 Draw the activity layer in the timeline: ruler band, outlines, actor badge, 100 ms coalescing, 3 s fade,
      skipped when the person is editing, capped at 200. Verify:
      - UI tests of each scenario;
      - the flood test (1,000 applies in 10 s): batching and the 200 cap in the unit test. Record in Results.
- [x] 4.3a (Windows) Frame time under 16 ms for the 1,000-apply flood, measured in the built app on both systems (moved
      out of the jsdom unit test on 2026-11-28 because its wall-clock numbers depend on machine load;
      docs/flaky-tests.md).
      Open (2026-12-03, Windows): app e2e flow "activity flood" (1,000 control-link applies, 400 items, 200 outlined,
      no long tasks). Debug build, machine busy with a parallel build: 696 of 1,000 applies landed (the rest were
      refused as busy when 80 were in flight; the flow now keeps 16 in flight), frame interval p50 13.4 ms, p95
      26.7 ms. Release build: 1,000 applies in 18.1 s, frame interval p50 39.9 ms, p95 40.1 ms, max 93.5 ms, no long
      task: the steady 40 ms points to the page's frames being throttled (window not in front) rather than to work
      per frame, so this is not a valid measurement yet.
      Still open (2026-12-03, batch B8c): measured with the window in front, maximised and topmost (flow "activity
      flood in front"; idle frames 13.3 ms at 74 Hz). Release: 1,000 applies in 14.2 s, p50 13.3 ms, p95 26.7 ms,
      124 of 968 frames over 16.7 ms, no long task. Valid now, and over budget; design.md Results.
      Done (2026-12-04, Windows, batch B9c): views after agents' changes paced to one per 50 ms, an unchanged
      viewer picture not sent again, and no fade-in on the outlines. Release build, five runs: p95 13.4–13.5 ms,
      2–7 of about 930 frames over 16.7 ms (design.md Results, "Flood within the frame budget").
- [ ] 4.3b (macOS) Frame time under 16 ms for the 1,000-apply flood, measured in the built app on both systems (moved
      out of the jsdom unit test on 2026-11-28 because its wall-clock numbers depend on machine load;
      docs/flaky-tests.md).

## 5. History by actor

- [x] 5.1 Group revisions by actor in the History panel, and add "Undo this agent's changes" using actor-scoped undo.
      Verify with UI tests for the undo-one-agent and conflict scenarios.

## 6. Integration checks

- [x] 6.1a (Windows) On built apps on macOS and Windows:
      - mention an item and have the assistant edit it;
      - run Claude Code over MCP while the person watches the outlines and badge;
      - undo Claude Code's changes from History.
      Record the results.
      Done (2026-12-03, release build, installed Claude Code 2.1.332): app e2e flow "chat with installed claude: mention
      ..."; mention edit, outlines and badge during a Claude Code MCP session, its changes undone from History while the
      chat's edit stayed; design.md Results.
- [ ] 6.1b (macOS) On built apps on macOS and Windows:
      - mention an item and have the assistant edit it;
      - run Claude Code over MCP while the person watches the outlines and badge;
      - undo Claude Code's changes from History.
      Record the results.
