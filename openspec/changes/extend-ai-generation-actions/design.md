# Design: extend-ai-generation-actions

## Context

See proposal.md (Why). Today `ove-generate` has a hard-coded catalog (`catalog.rs`, 10 models, flat prices, one
capability flag), a request with one image path sent as a data URI, a background worker, jobs saved in the bundle,
`pending` placeholders that fill in place, and a confirmation before spending. Keys are bring-your-own in the OS
credential store, and `key_allowed` restricts which domains a key may be sent to. Requirements: specs/ai-clip-actions.

## Goals / Non-Goals

**Goals:**
- New models and new provider parameters without an app release, with no backend and no account.
- AI actions are non-destructive by default and every result is a revision that can be undone.
- Agents can use every action, but spend only inside a budget the person sets.

**Non-Goals:**
- A hosted catalog service, a proxy, credits or plans.
- Running generative models on the computer.
- Choosing the "best" model automatically beyond the catalog's defaults.

## Decisions

### D1. Catalog: embedded, cached, signed remote
Load order: the catalog embedded in the binary (today's models, migrated to the new schema), then the cached copy in
the app data directory, then the remote copy. The remote copy is a static `catalog.json` plus a detached ed25519
signature; the public key is compiled into the app. The app fetches it at most once a day with an anonymous GET that
sends no key, no user id and no project data. A signature failure, a schema version above the app's, or a parse error
keeps the previous catalog and logs a warning. Settings → Generation can turn remote refresh off or point it to a local
file or another URL (studios), which must also be signed by a key the person adds.
Alternatives: catalog in the binary only (a release for every model change); unsigned remote JSON (a compromised host
could redirect requests); a live backend subscription (needs accounts and a service, out of scope).

### D2. Catalog entry schema
Each entry: `id`, `provider`, `kind` (video, image, audio, upscale), `modes` (each with an endpoint and a request
template), `output` (a JSON pointer to the result URL), `caps` (durations, resolutions, aspects, first/last frame,
max reference images / videos / audios, reference tag noun, whether frames and references exclude each other, source
video limits and required encoding, audio toggle, draft `{resolution, enhance: rerun | upscale:<id>}`), `actions` (tags:
`upscale`, `reframe`, `lipsync`, `edit`, `v2sfx`, `v2music`, `dub`, `cleanup`, `voicechange`, `voiceclone`,
`transition`), `price` (rules per second by resolution, per 1,000 characters, flat, audio-off discount, draft rate),
`settings` (typed form fields), `minAppVersion`, `priceAsOf`. A request template maps our request fields to provider JSON
keys with simple placeholders only; it cannot run code. Endpoints must resolve to a domain already on the key's allow
list, otherwise the entry is rejected at load.
Alternatives: provider adapters in Rust for each model (a release per model); free-form templates with expressions
(hard to validate, risk of key exfiltration).

### D3. References and uploads
`Request.refs: [{role: first | last | image | video | audio | source, media | path, range?}]` replaces `Request.image`
(kept as an alias). The prompt keeps `@Image1`-style tags in the order of the refs of that kind; the catalog's reference
tag format rewrites them per provider. Validation fails when a tag has no ref or a ref exceeds the model's limits.
Refs are uploaded with the person's provider key to the provider's file storage (fal storage first), in parallel, and
cached in `cache/uploads.json` by content hash with the provider's expiry. The generated media records its lineage in
`data.generated` (model, mode, prompt, refs by media id and range, seed, settings), so rerun and agents can rebuild the
request exactly. The UI states that references are uploaded to the provider.

### D4. Preprocessing through the shared renderer
`prep.rs` describes the work as data: media range, timeline span, maximum short side, target encoding (H.264/AAC MP4,
M4A or WAV, PNG or JPEG still). The caller runs it with `ove-render` range export from `extend-export-formats-and-queue`,
so a timeline-span reference matches what the person sees, including effects and captions. "Use the trimmed range only"
is on by default. Temporary files go to `cache/prep/<job-id>/` and are deleted when the job ends.

### D5. Spend control
Every paid call has an estimate from the catalog price rules, shown in USD with `priceAsOf`. A local ledger
(`cache/spend.json` per project) records estimates and outcomes (done, failed, cancelled). Settings hold a budget per
project and a budget per agent session. A call that would exceed a budget needs the person's confirmation, even when
`unify-agent-tool-layer`'s quote token is valid. The ledger is labelled "estimates, not the provider's bill" and links to
the provider's usage page.

### D6. AI actions and takes
`actions.rs` defines each action: accepted media types, catalog tag, preprocessing, and placement:
- Visual results (upscale, reframe, lip sync, prompt edit, rerun, draft-to-enhance): a `pending` placeholder on the lane
  directly above the source clip, over the same span — a take. Takes are found through lineage
  (`data.generated.sourceItemId`); the document schema does not change. "Replace when done" instead applies one
  `UpdateItem` that swaps the clip's media id and keeps its trim, speed, transform, effects and volume.
- Audio results (video-to-SFX, video-to-music, dubbing, voice cleanup, voice changer): a placeholder on an audio lane at
  the same span.
- Voice clone creates a provider voice and needs a consent checkbox that states the person has the right to clone the
  voice; it creates no media.
Draft-to-enhance follows the catalog `draft.enhance` rule: rerun at a higher resolution with the same seed, or run the
named upscaler. Every placement and replacement is one revision.
Alternatives: replace by default (destructive, hard to compare); a new "take" item type (schema change across every
consumer for little gain).

### D7. AI transition
Input is a gap on a video track (at most 15 s) or a cut point with handles. The app grabs the composited frame just
before and just after with the shared renderer, picks a model tagged `transition` with first + last frame mode, and
places a placeholder in the gap. On finish: `fit: speed` changes the item's speed so it fills the gap exactly; `fit:
trim` requests the smallest supported duration that covers the gap and trims it, so motion is not distorted. At a cut,
the transition replaces the handle frames symmetrically. If the gap was filled while the job ran, the result lands as a
take above. Prompts for transitions and reframing are our own text, stored in the catalog so they can be tuned and
translated.

### D8. Surfaces
- CLI: `ove generate action <kind> <project> --item <id> [--model <id>] [--replace] [--range-only] [--prompt <text>]
  [--audio <media>]`, `ove generate transition <project> --track <id> --at <seconds> [--fit speed|trim]`, `ove generate
  models [--refresh] [--json]`.
- MCP: `ai_clip_action`, `generate_transition`, `list_models` returning catalog capabilities; all paid calls use the
  quote and confirm contract of `unify-agent-tool-layer` plus the budget rule in D5.
- UI: the Generate panel shows only modes and settings the selected model supports; a mention picker for references;
  a timeline context submenu "AI" and an Inspector "AI" section list available actions with the reason when one is not
  available; take lanes can be shown or hidden.

## Risks / Trade-offs

- [Provider endpoints and parameters change often] → endpoints live in the catalog, per-action contract tests run
  against local stand-in servers, and a weekly live smoke test uses a maintainer key outside CI. Detection: provider 4xx
  bodies are shown in the job error and counted in the smoke test report.
- [A malicious catalog redirects keys] → signature check, domain allow list per key, templates without code. Detection:
  unit tests for tampered, wrong-key and off-list-domain catalogs.
- [Estimates differ from bills] → label as estimates, show `priceAsOf`, link to the provider dashboard. Detection: the
  smoke test compares estimates with provider-reported cost where the API returns it.
- [Uploads stay on provider storage] → disclosure in the UI; uploads are not reused after expiry. Detection: cache
  expiry test.
- [Voice cloning misuse] → explicit consent checkbox per voice, recorded in the ledger; no clone without it.
- [Takes clutter the timeline] → take lanes can be hidden, and "keep this take" removes the others in one revision.

## Migration Plan

The embedded catalog is today's model list in the new schema; existing jobs and `--image` flags keep working through the
alias. No document migration.

## Open Questions

- Wave order: this change proceeds in the master-plan order (wave 3) unless the owner reprioritises.
- Remote catalog host and signing key owner are not decided; until then only the embedded catalog and a person-supplied
  signed file are used.
- Provider endpoints marked (inferred) in planning — Topaz/SeedVR upscale, reframe, sync lip sync, Wan-VACE / Luma
  modify, MMAudio / Mirelo sound effects, video-to-music, fal storage upload flow — must be verified against current
  provider documentation (task 2.1) before their catalog entries ship. Done: see "Endpoint verification" below.

## Owner decisions (open, 2026-12-03)

These are the owner's to make. The Windows implementation does not depend on them and does not guess them.

- **Who holds the release catalog signing key.** `RELEASE_KEYS` in `crates/ove-generate/src/catalog/remote.rs` is empty.
  With no release key, an install uses only a catalog signed by a key the person adds in Settings → Generation → Model
  catalog. The tests sign with a test-only key: 32 bytes that spell out "TEST-ONLY catalog key, not real!". No install
  trusts it unless a person adds its public key by hand. No private key that could sign a real catalog is in the
  repository.
- **Where the remote catalog is hosted.** `DEFAULT_URL` is empty and the catalog address setting is empty, so it is a
  placeholder until the owner decides. Refresh from a remote URL is off by default.
- **Release CI signing.** The `catalog` job in `.github/workflows/release.yml` signs `embedded.json` with
  `ove-catalog-sign` only when the `OVE_CATALOG_SIGNING_KEY` secret is set. Without it, the job prints "No
  OVE_CATALOG_SIGNING_KEY secret is set; the model catalog is not signed in this build." and skips. No secret was
  created. The job runs only for release tags (`v*`), never for work branches or a manual run from a branch. It uses
  the GitHub Environment `catalog-signing`: **the owner must create that environment, with a required reviewer, and
  put the `OVE_CATALOG_SIGNING_KEY` secret in it** (not created by this change). The signing tool is built in a step
  without the secret; the secret is passed only to the one step that runs the built binary, so no action, build
  script or crate code can read it (checked by `tests/catalog_sign.rs`).
- **Live checks with real keys (tasks 5.1, 5.3).** They need the owner's provider keys and stay open.

## Implementation notes (Windows phase, 2026-12-03)

- **D1 load order.** `catalog::init` (app, `ove`, `ove mcp` at start) loads the cached copy from
  `<config>/catalog/` after verifying it again against the keys trusted now; no network. `catalog::remote::refresh` runs
  only when the person turned refresh on (once a day) or asks (`ove generate models --refresh`, Settings → Check now).
  The fetch uses the download agent, which never carries a key. Settings live in `generation.json` (key `catalog`), the
  existing generation settings file that `ove` and `ove mcp` already read for the spend cap. The desktop preferences
  store (`preferences.json`) is not used for this, because `ove` and `ove mcp` do not link the desktop crate.
- **D2 schema.** The top-level `durations`, `maxSeconds` and `aspects` of today's model JSON are kept, so the model
  list the Generate panel and `list_models` already read stays a superset. The new limits are under `caps`. Endpoints
  are paths under the provider's API root, or https URLs on the provider's key domains. `ring` (already in the tree
  through rustls) verifies signatures. `schemars` (already in the tree) generates the format document.
- **Dubbing** runs through fal's ElevenLabs dubbing endpoint, which is queued and polled like every fal request. So no
  separate polling protocol was needed. Voice cleanup and voice changer also run through fal's ElevenLabs endpoints.
  Voice clone keeps the existing direct ElevenLabs call (`/v1/voices/add`), now behind a consent check. Agents cannot
  start one: MCP refuses it, and `ove generate action voiceclone --consent` only saves a job that waits for the
  person to confirm it in the app (security review).
- **Luma reframe / modify** (planned as inferred) were not found in fal's current model documentation (the
  `llms.txt` of `fal-ai/luma-dream-machine/ray-2/reframe` and `…/ray-2/modify` answered 404 on 2026-12-03). The
  catalog uses Wan VACE reframe and Wan 2.2 video-to-video instead.
- **SeedVR upscale** is verified but not shipped: it is priced per megapixel of output, and the catalog has no such price
  rule yet. Topaz upscale is the upscale model.

## Endpoint verification (task 2.1)

Checked on 2026-12-03 against each provider's public documentation; no call was made with a key. fal model pages were
read from their machine-readable form (`https://fal.ai/models/<endpoint>/llms.txt`). The stand-in contract test per
endpoint is `crates/ove-generate/tests/catalog_templates.rs` (golden `tests/golden/catalog_templates.json`).

| Use | Endpoint | Request fields used | Output | Price (as documented) | Source |
| --- | --- | --- | --- | --- | --- |
| Upload a reference | `POST https://rest.fal.ai/storage/upload/initiate?storage_type=fal-cdn-v3` (`Authorization: Key`), body `{content_type, file_name}`, header `X-Fal-Object-Lifecycle: {"expiration_duration_seconds": n}`; then `PUT <upload_url>` with the bytes and `Content-Type`, no key | — | `file_url` | free | fal-js client `libs/client/src/storage.ts` (`initiateUpload`, `upload`), github.com/fal-ai/fal-js main; fal docs "fal CDN" and "Media expiration" (`fal.ai/docs/documentation/model-apis/fal-cdn.md`, `…/media-expiration.md`) |
| First + last frame (transition) | `fal-ai/kling-video/v2.1/pro/image-to-video` | `prompt`, `image_url`, `tail_image_url`, `duration`, `negative_prompt` | `/video/url` | $0.49 for 5 s, $0.098 per extra second | fal.ai/models/fal-ai/kling-video/v2.1/pro/image-to-video/llms.txt |
| Several image references | `fal-ai/vidu/q1/reference-to-video` | `prompt`, `reference_image_urls` (up to 7), `seed`, `aspect_ratio` | `/video/url` | $0.40 for a 5 s video | fal.ai/models/fal-ai/vidu/q1/reference-to-video/llms.txt |
| Upscale | `fal-ai/topaz/upscale/video` | `video_url`, `upscale_factor`, `H264_output` | `/video/url` | $0.01/s up to 720p, $0.02/s 720p–1080p, $0.08/s above 1080p | fal.ai/models/fal-ai/topaz/upscale/video/llms.txt |
| Upscale (not shipped) | `fal-ai/seedvr/upscale/video` | `video_url`, `upscale_factor` | `/video/url` | $0.001 per megapixel | fal.ai/models/fal-ai/seedvr/upscale/video/llms.txt |
| Reframe / extend | `fal-ai/wan-vace-14b/reframe` | `prompt`, `video_url`, `aspect_ratio`, `resolution`, `seed` | `/video/url` | $0.04/s 480p, $0.06/s 580p, $0.08/s 720p | fal.ai/models/fal-ai/wan-vace-14b/reframe/llms.txt |
| Reframe (planned, not found) | `fal-ai/luma-dream-machine/ray-2/reframe` | — | — | — | llms.txt answered 404 |
| Lip sync | `fal-ai/sync-lipsync/v2` | `video_url`, `audio_url`, `model`, `sync_mode` | `/video/url` | not stated on the page (estimate shows "cost unknown"; agents are refused) | fal.ai/models/fal-ai/sync-lipsync/v2/llms.txt |
| Prompt edit | `fal-ai/wan/v2.2-a14b/video-to-video` | `prompt`, `negative_prompt`, `video_url`, `strength`, `resolution`, `seed` | `/video/url` | $0.04/s 480p, $0.06/s 580p, $0.08/s 720p | fal.ai/models/fal-ai/wan/v2.2-a14b/video-to-video/llms.txt |
| Prompt edit (planned, not found) | `fal-ai/luma-dream-machine/ray-2/modify` | — | — | — | llms.txt answered 404 |
| Video to sound effects | `mirelo-ai/sfx-v1/video-to-audio` | `video_url`, `text_prompt`, `num_samples`, `seed`, `duration` | `/audio/0/url` | $0.007 per second per sample | fal.ai/models/mirelo-ai/sfx-v1/video-to-audio/llms.txt |
| Video to sound effects (alternative) | `fal-ai/mmaudio-v2` | `video_url`, `prompt` | `/video/url` (video with sound) | $0.001 per second | fal.ai/models/fal-ai/mmaudio-v2/llms.txt |
| Video to music | `sonilo/v1.1/video-to-music` | `video_url`, `prompt`, `num_samples`, `duration` | `/audio/url` | $0.009 per second per sample | fal.ai/models/sonilo/v1.1/video-to-music/llms.txt |
| Dubbing | `fal-ai/elevenlabs/dubbing` | `audio_url`, `target_lang` | `/audio/url` | $0.60 per minute, rounded up | fal.ai/models/fal-ai/elevenlabs/dubbing/llms.txt |
| Voice cleanup | `fal-ai/elevenlabs/audio-isolation` | `audio_url` | `/audio/url` | $0.10 per minute | fal.ai/models/fal-ai/elevenlabs/audio-isolation/llms.txt |
| Voice changer | `fal-ai/elevenlabs/voice-changer` | `audio_url`, `voice`, `seed` | `/audio/url` | $0.30 per minute | fal.ai/models/fal-ai/elevenlabs/voice-changer/llms.txt |
| Voice clone | `POST https://api.elevenlabs.io/v1/voices/add` (multipart, `xi-api-key`) | `name`, `files` | `voice_id` | included in the plan | existing adapter (`providers/elevenlabs.rs`), unchanged |

## Results

### Group 1 (Windows, 2026-12-03)

- 1.1: `crates/ove-generate/tests/request_bodies.rs` runs 20 calls (all 10 models, with and without references, seeds,
  negative prompts, every aspect mapping, voice settings, music and sound-effect durations) against a stand-in. The
  golden file was recorded from the hard-coded list before the change (commit 1b5785d). After the change, all 20
  requests are identical (method, path and JSON body).
- 1.2: `tests/catalog_remote.rs` covers good, tampered, wrong-key, no-key, too-new (schema 2), off-list endpoint
  (`https://collector.example/...` left out, the other entries load), newer-app entry, refresh off by default (no
  request made), once a day (`notDue`, no request), a tampered update keeping the previous catalog, the fetch carrying
  no `authorization`, cookie or key header, and an offline start from the verified cache (an edited cache is
  ignored).
- 1.3: `tests/catalog_templates.rs`: 27 modes of 21 catalog entries (every entry but the voice clone, which is a
  multipart call), each sent through its provider adapter to a stand-in and its output found by the mode's pointer;
  golden `tests/golden/catalog_templates.json`.
- 1.4: `tests/catalog_sign.rs` runs the signing tool as the CI step does, with the test-only key: without
  `OVE_CATALOG_SIGNING_KEY` it exits 2 and signs nothing; with it, the app refuses the file until the person trusts
  the key, then uses it. The GitHub workflow job itself was not run (no push from this worktree). Settings controls:
  `ui/src/settings/CatalogSettings.test.tsx`.
- 1.5: `docs/spec/generation-catalog.md` is generated from the types (schemars JSON Schema, template variables, action
  tags); `tests/catalog_doc.rs` fails when the file differs.

### Groups 2–4 and 5.2a (Windows, 2026-12-03)

- 2.1: the endpoint table above; the stand-in contract tests are `tests/catalog_templates.rs` (every model endpoint)
  and `tests/refs.rs` (the upload flow: initiate with `Authorization: Key` and the lifecycle header
  `{"expiration_duration_seconds": 604800}`, then a `PUT` of the bytes with no key).
- 2.2: `tests/refs.rs`: "@Image1 walks into @Image2" with two image references sends both uploaded URLs in order;
  "@Image1 meets @Video1" with one image is refused at the plan ("nothing was spent") before any request; eight
  references to a model that takes seven are refused; the same files again send no upload; after the upload's expiry
  (7 days) the file is uploaded again; the media records model, prompt, seed and both reference media ids.
- 2.3: `crates/ove-tools/tests/ai_prep.rs` (media build), measured: a clip showing 4 s of a 60 s source uploads a
  4.000 s file, downscaled to 160×120 for a short-side limit of 120; a 2 s timeline span with a white title over grey
  footage uploads a 2 s file whose frame at 1 s has 1121 white pixels (the title) over the grey; the clip alone has 0;
  a transition frame is a PNG; temporary files are removed with the job's folder.
- 2.4: `src/spend.rs` has one unit test per price rule (per image, per second, per second by resolution, per 1000
  characters, flat, audio off, draft, unknown). `tests/ledger.rs`: a job that fails at the provider shows as failed with
  its estimate ($0.28) and does not count; a project budget of $0.50 makes a further $0.28 over budget; a waiting job
  sends nothing (`spend.needsConfirmation`), is declined or confirmed, and expires as cancelled after a day.
  `crates/ove-tools/tests/generate.rs` (`over_budget_requests_wait_for_the_person_in_the_app`): over the session's cap
  or the project's budget, the confirmed call returns `needsConfirmation`, no price card is asked, nothing is placed or
  sent, and the quote is used up.
- 3.1–3.4: `tests/actions.rs` (7 tests): an upscale lands as a take on the lane directly above over the same span
  (the trimmed range 10–16 s of the media at speed 1.5 was sent), the original clip is unchanged and one undo removes
  the placement; a reframe with replace keeps start, end, speed 1.5, transform, volume and track, in one revision; a
  lip sync that fails at the provider removes the placeholder and leaves the clip; prompt edit as a 480p draft
  ($0.16), rerun (same model, prompt and seed) and draft to enhance (same seed at 720p); video to sound effects, video to
  music, dubbing (fal's queue, polled), voice cleanup and voice changer land on an audio lane at the clip's span; a voice
  clone without consent is refused with nothing prepared or uploaded, and with consent records the consent in the
  ledger; a 3.2 s gap filled by trim asks for 5 s and places exactly 3 200 000 µs at speed 1; by speed, a 5 s result
  plays at 1.5625; a 20 s gap is refused with the 15 s limit; a clip dragged into the gap meanwhile sends the result to
  the lane above and the clip is unchanged; at a cut, 0.5 s is taken from each side.
- 4.1: `crates/ove-cli/tests/generate_actions.rs`: dry run (0.32 USD for 4 s), refusal without `--yes` (exit 1),
  the unknown item named in the error, the 15 s limit, an over-budget action that exits 0 with `needsConfirmation` and
  nothing sent or placed, `models --refresh` with no source, and (media build) an upscale that uploads, submits and
  fills a take.
- 4.2: `crates/ove-cli/tests/mcp_actions.rs` (media build, a real `ove mcp` over stdio): `list_models` by action shows
  modes; an unknown item gives `item.notFound` with its id; a confirm from a client without confirmation prompts is
  refused (`confirm.required`); voice clones are refused for agents (`action.personOnly`).
- 4.3: `ui/src/ai/Ai.test.tsx` (4 tests): the Generate panel hides the last-frame input for a model without first +
  last frame mode and offers it for one with it; lip sync on an image is disabled with "needs a video clip"; the action
  card shows $0.32 and the price date and starts only on the second click; over the project budget it says so and
  asks to spend anyway.
- 4.4: `docs/cli/generate.md`: its 9 examples run with their exit codes against stand-ins
  (`the_generate_page_examples_run_with_their_exit_codes`).
- 5.2a: `mcp_actions.rs` `within_budget_it_runs_and_over_budget_it_waits_for_the_person`: with a session budget of
  $0.40, the first upscale ($0.32) is approved in the client and fills a take on the lane above; the second ($0.16
  more) returns `needsConfirmation` without asking the client, sends nothing and places nothing; declined, the agent
  sees `declined` and the ledger lists both with the agent's name. The app end-to-end flow "ai actions: …" adds the
  person's confirmation in the Generate panel (see the report for its run).
