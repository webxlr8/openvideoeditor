# Owner checklist

These checks need the owner's machines, accounts or approval. Everything that can run on the Windows development
machine is not listed here; it is done there. Each row names the change and task. The task text in
`openspec/changes/<change>/tasks.md` is the source of truth, so this list adds no acceptance criteria of its own.
Record each measured number in that change's `design.md` under Results, tick the task, and delete the row here.

The rows are in order of what they unblock. Last updated: 2026-12-13 (macOS round).

## 1. FFmpeg rebuild: done

Rebuilt on Windows (2026-12-03) and on macOS (2026-12-13, Apple M4, for macOS 14 with dav1d, libvpx and opus from
pinned sources). Both read PNG and have their platform's hardware encoders; OpenH264 is left out (see "Decisions").

## 2. CI on macOS: done

CI runs on GitHub's macOS and Windows runners (Linux dropped, 2026-12-01). The effect goldens, the transcript property
test and the thread-priority readback pass on macOS. Left: one fully green run on both systems (audio-mixing 7.3,
audio-intelligence 5.3, harden-for-alpha 6.5, desktop-shell 1.3b). The hosted macOS runner is a virtual machine whose
VideoToolbox H.264 frames differ from software decode (a real M4 matches bit for bit); the hardware test now prints
how they differ.

## 3. Hands-on on the Mac (built app)

The automated macOS checks ran on an Apple M4 on 2026-12-13 (numbers in each change's design.md Results). These still
need someone to work the built app on a Mac (an agent with computer use can do most of them with the person's OK):

| Change | Tasks |
|---|---|
| add-model-runtime | 1.2 (macOS spike row: needs the spike models from `tools/model-spike`), 5.1, 5.2, 5.3 |
| fix-render-and-edit-correctness | 6.1 (macOS half) |
| unify-agent-tool-layer | 8.1, 8.2, 8.3 (macOS half; 8.2 also needs real provider keys) |
| add-edit-planners-and-links | 6.2 (macOS half) |
| add-transcript-editing | 6.1 (macOS half) |
| add-audio-mixing-and-monitoring | 7.1 (macOS half) |
| extend-export-formats-and-queue | 6.1, 6.2, 6.3 (macOS half) |
| add-background-tasks-and-media-derivatives | 7.1, 7.2, 7.3 (macOS half) |
| add-speakers-and-caption-tools | 4.1, 4.2 (macOS half) |
| add-settings-and-templates, add-agent-cli-and-mcp | 1.4b / 3.4b: Settings → Add to PATH (asks for the administrator password), 3.5b: Open in Terminal |

## 4. GPU and reference hardware

| Change | Tasks |
|---|---|
| add-transcript-editing | 1.2 (Vulkan on Windows), 6.3 (cut planning on both reference machines) |
| add-edit-planners-and-links | 5.3 (two-up viewer timing) |
| add-background-tasks-and-media-derivatives | 7.1 (4K 10-bit playback during background load) |

## 5. Real accounts and data

| Change | Tasks |
|---|---|
| add-ai-generation | 1.4 (live provider APIs with real keys) |
| add-semantic-media-search | 3.1 (recall@5/@10 on a labelled set of the owner's footage) |
| add-transcript-editing | 3.1 (precision and recall on a labelled 10-minute interview: supply the recording) |
| add-speakers-and-caption-tools | 1.2 (DER on a labelled real 2-person interview; the measured 0% is on synthetic voices and 5% on a 25 s real sample) |

## Decisions only the owner can make

- OpenH264 patent coverage. Cisco's patent licence covers only the binaries Cisco itself distributes, not an
  OpenH264 we compile into our FFmpeg build. Options: ship as built; download Cisco's binary at run time; or leave
  OpenH264 out.
  **Decided 2026-11-28: left out for now** (the owner took the CTO and CEO recommendation; it can be added back).
  Releases build FFmpeg with `OVE_FFMPEG_OPENH264=0` (`release.yml`); H.264 export uses Media Foundation, VideoToolbox
  or a GPU vendor's encoder.
- Licences for DirectML and SVT-AV1. Both stay off until decided.
- A host and signing key for the remote model catalog. It stays off until decided.
- A self-hosted mirror for the ONNX Runtime library. The official PyPI wheels are used meanwhile.
- Licence sign-off for the semantic search model (add-semantic-media-search task 1.1): SigLIP 2 weights and the
  tokenizer files. Release of semantic search is blocked on it. The model is a 0.76 GB opt-in download.
- extend-ai-generation-actions: the remote model catalog's daily fetch, and creating and storing its ed25519 release
  signing key (task 1.4), before that change starts. Also real provider keys for its live checks (5.1, 5.3).
- **One hosting policy for our own model exports.** Should we host our own model exports as versioned GitHub release
  assets of this repository, pinned by SHA-256 and size, with NOTICE files? Hosting means publishing outside this
  machine. Approving a host is not approving a licence: each model's licence row stays separate. Assets:
  - Beat This small, as our ONNX export (add-audio-intelligence). Code and weights are MIT. Users cannot download the
    beat model until it is hosted.
  - SigLIP 2, our smaller export (0.56 GB instead of 0.76 GB; add-semantic-media-search). Until it is hosted, the
    upstream conversion's fp16 files are used.
  - Later: the speaker-diarization model (add-speakers-and-caption-tools) and the subject-matte model
    (add-color-management-and-subject-mattes), if their upstream files are not usable as published.
- Creating a public community skills repository.
- Any place agent feedback reports could be sent. Today they are copied by hand only.
