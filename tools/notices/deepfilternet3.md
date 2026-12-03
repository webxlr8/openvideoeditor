# Speech clean-up model: DeepFilterNet3

Used by: the denoise amount (`denoise`, `ove audio denoise`, `denoise_audio`), change add-audio-intelligence. The
model's three graphs run through the shared ONNX runtime; the signal processing around them is our own
(`crates/ove-analyze/src/denoise.rs`).

## Licence

Code and model weights are dual-licensed MIT or Apache-2.0. The project README says: "All code and model weights in
this repository are dual-licensed under either: MIT License … Apache License, Version 2.0 … at your option."
Copyright (c) 2021 Hendrik Schröter. Checked 2026-11-27 at https://github.com/Rikorose/DeepFilterNet (LICENSE-MIT,
LICENSE-APACHE). We use it under the MIT licence:

MIT License

Copyright (c) 2021 Hendrik Schröter

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to
permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

## Pins

Downloaded on first use (8.6 MB, below the consent limit) from the project's own release archive at a fixed commit;
the archive and each extracted graph are checked by size and SHA-256 (`crates/ove-models/src/manifest.rs`,
`dfn3_manifest`).

| File | Bytes | SHA-256 |
| --- | --- | --- |
| `DeepFilterNet3_onnx.tar.gz` (commit 84d57ec2c08fe08e68a13fb32a58cd7092060a0f) | 7,983,136 | `c94d91f70911001c946e0fabb4aa9adc37045f45a03b56008cb0c8244cb63616` |
| `enc.onnx` | 1,954,042 | `7c5399d3da8a50ebef1c1a0ae421b33376aa5e45d0e92df16da7e83c9c131916` |
| `erb_dec.onnx` | 3,292,397 | `ab669a1d10afe20911728b33053a452071042317a90581092b325da7b2f9d895` |
| `df_dec.onnx` | 3,340,803 | `23114ce3b0f6464b763ee62f7bb8aab6b2a129a21eabd5bcfe59413db05f278a` |
