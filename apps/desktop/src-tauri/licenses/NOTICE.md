# Third-party software in OpenVideoEditor

OpenVideoEditor includes the following third-party software. Their licences are in this folder.

## FFmpeg 9.0.2: LGPL 2.1 or later

The app loads FFmpeg's shared libraries: avcodec, avformat, avutil, swscale and swresample. They are built from the
unmodified FFmpeg 9.0.2 source with only LGPL components enabled, and dynamically linked, so you can replace them with
your own build of the same version.

- Licence: `FFmpeg-LGPL-2.1.txt`.
- Source:
  - FFmpeg: https://ffmpeg.org/releases/ffmpeg-9.0.2.tar.xz (sha256
    8c3850283eb25fa026482078a04051e0be17347b09ef81a0849bec15a96e002e).
  - The same tarball and the scripts that configure and build it (`ffmpeg-build-scripts.tar.gz`) are attached to
    every OpenVideoEditor release, next to the installers.
- Build configuration: `generated/ffmpeg-buildconf.txt`.

FFmpeg is a trademark of Fabrice Bellard, originator of the FFmpeg project.

## dav1d: BSD 2-Clause

AV1 decoding, as a shared library used by FFmpeg. Licence: `dav1d-BSD-2-Clause.txt`.

## zlib 1.3.1: zlib licence

Compression inside FFmpeg on Windows. Licence: `zlib.txt`.

## libvpx and Opus: BSD 3-Clause

VP9 and Opus encoding for export, as shared libraries used by FFmpeg. Licences:
`generated/libvpx-BSD-3-Clause.txt` and `generated/opus-BSD-3-Clause.txt`.

## Rust crates

The app and the `ove` command line are written in Rust. The crates they include, and their licences (MIT, Apache-2.0,
BSD, ISC, Zlib, MPL-2.0 and similar permissive licences), are listed in `generated/THIRD-PARTY-RUST.md`.

## User interface

The interface uses React, React DOM and their scheduler (MIT, © Meta Platforms, Inc. and affiliates) and the Tauri
JavaScript API (MIT or Apache-2.0, © Tauri Programme within The Commons Conservancy). Their licence files are in
`generated/js/`.

## Assistant logos

The logos of Claude, Codex, OpenCode, Hermes, Kimi and Grok are shown to identify the assistants the app can work
with. They are trademarks of their owners (Anthropic, OpenAI, Anomaly, Nous Research, Moonshot AI, xAI); showing
them does not mean those companies endorse or are affiliated with this app. The drawings come from LobeHub's icon
set (MIT, © 2023 LobeHub; licence: `lobehub-icons-MIT.txt`).

## Speech recognition

Captions use whisper.cpp and ggml (MIT, © The ggml authors), compiled into the app (licence:
`generated/whisper.cpp-MIT.txt`). Speech models are downloaded on first use from their original publisher and are
not part of the installer.

## Inference runtime

Voice activity detection and other local models run on ONNX Runtime 1.32.0 (MIT, © Microsoft Corporation). It is
not part of the installer: it downloads only after you agree (Settings → Storage, or `ove models install onnxruntime
--yes`), from the official Python wheel on the Python package index, checked against pinned SHA-256 hashes. Its
licence (`LICENSE`) and its third-party notices (`ThirdPartyNotices.txt`) are installed next to the library in the
model store, in `models/onnxruntime/1.32.0/`.
