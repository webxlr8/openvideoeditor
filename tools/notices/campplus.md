# Speaker model: CAM++ (VoxCeleb, English)

Used by: speaker detection (`ove speakers`, `identify_speakers`, the Audio panel Speakers section), change
add-speakers-and-caption-tools.

## Licence

The weights are released under the Apache License 2.0. Checked 2026-12-02:

- The model card of `iic/speech_campplus_sv_en_voxceleb_16k` on ModelScope states `license: Apache License 2.0`
  (README.md front matter at commit `032b8131a7ad812f87061955ca974c99060c5a03`, and the `License` field of the
  ModelScope model API). The license applies to the published checkpoint `campplus_voxceleb.bin`, which is the weights.
- The code that defines the network (the 3D-Speaker toolkit) is also Apache-2.0. The app does not include that code.
- The model was trained on VoxCeleb2. VoxCeleb is published under CC BY 4.0. The dataset licence is about the data,
  not the weights; the weights' publisher releases them under Apache-2.0.

The ONNX file the app uses is the conversion published by the sherpa-onnx project (Apache-2.0) as a release asset.
Its metadata names the source model: `comment: This model is from iic/speech_campplus_sv_en_voxceleb_16k`. A
conversion of Apache-2.0 weights stays under Apache-2.0.

Apache License 2.0: https://www.apache.org/licenses/LICENSE-2.0. The app shows the licence name in Settings > Storage
and in the download prompt, and ships this notice.

## Parity with the source checkpoint

The conversion was checked against the source checkpoint before pinning (2026-12-02, Windows x64, CPU PyTorch 2.15,
ONNX Runtime 1.32.0). The checkpoint was loaded with `weights_only=True` into the toolkit's network definition
(speakerlab 0.0.6, installed into the check's virtual environment only, by hash), and both ran on the same 80-band
filter-bank features of the three example recordings in the model repository:

| Recording | Frames | Cosine (checkpoint, ONNX) | Largest absolute difference |
| --- | --- | --- | --- |
| speaker1_a_en_16k.wav | 778 | 1.000000 | 1.5e-05 |
| speaker1_b_en_16k.wav | 626 | 1.000000 | 8.6e-06 |
| speaker2_a_en_16k.wav | 778 | 1.000000 | 6.9e-06 |

Same speaker (1a, 1b): cosine 0.794. Different speakers: -0.089 and -0.218.

## Pins

| File | Bytes | SHA-256 |
| --- | --- | --- |
| `campplus_voxceleb.bin` (source checkpoint, ModelScope, commit `032b8131…`) | 29,357,703 | `5b1a88b6f8d85826fabef804779c3372b42f3af21457fa48bd5c097c0686b2de` |
| `3dspeaker_speech_campplus_sv_en_voxceleb_16k.onnx` (the file the app downloads) | 29,596,979 | `98daf9bcf1c8abf3db374fec4c27a5eda7c58705bb3f180d057b085a72a88bb5` |

Download location: `https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/3dspeaker_speech_campplus_sv_en_voxceleb_16k.onnx`
(the tag name is spelled this way upstream). Release assets can be uploaded again under the same name; this asset
was last uploaded on 2026-11-19. The app checks size and SHA-256 after the download and refuses any other file, so
a changed upload fails to install instead of running. If that happens, the model falls under the owner's hosting
decision in docs/owner-checklist.md.

Consent: the download is 29.6 MB. It always needs the person's consent (Settings > Storage, the Speakers section's
download button, or `ove models install campplus-voxceleb --yes` typed at a terminal). Agents and MCP calls never
start it.
