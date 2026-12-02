"""Reference filter-bank frames for the speaker model's input (add-speakers-and-caption-tools task 1.2).

Writes crates/ove-analyze/tests/golden/speaker_fbank.json: the reference implementation's 80-band filter bank
(torchaudio.compliance.kaldi.fbank, the input the speaker model was trained on, no dither) of a deterministic
1.5 s test signal, with the mean over time removed as the model expects. The Rust test builds the same signal with
the same integer arithmetic and compares.

  OVE_PYTHON -I tools/model-spike/speaker_fbank_reference.py <out.json>
"""
import json
import math
import sys

import torch
import torchaudio

RATE = 16000
N = 24000  # 1.5 s, one speaker window


def signal():
    """Two tones, a chirp and noise from a 31-bit linear congruential generator, quantised to 16 bits."""
    s = 12345
    out = []
    for n in range(N):
        s = (s * 1103515245 + 12345) % (1 << 31)
        noise = s / (1 << 31) * 2.0 - 1.0
        t = n / RATE
        x = 0.3 * math.sin(2 * math.pi * 220.0 * t) + 0.2 * math.sin(2 * math.pi * 1375.5 * t + 0.5)
        x += 0.15 * math.sin(2 * math.pi * (300.0 + 1500.0 * t) * t) + 0.1 * noise
        q = max(-32768, min(32767, int(round(x * 32767.0))))
        out.append(q / 32768.0)
    return out


def main():
    wav = torch.tensor(signal(), dtype=torch.float32).unsqueeze(0)
    feat = torchaudio.compliance.kaldi.fbank(wav, num_mel_bins=80, sample_frequency=RATE, dither=0.0)
    raw = feat.clone()
    feat = feat - feat.mean(0, keepdim=True)
    rows = [0, 1, 37, 74, feat.shape[0] - 1]
    out = {
        "about": "torchaudio.compliance.kaldi.fbank(num_mel_bins=80, dither=0) of the test signal in "
        "tools/model-spike/speaker_fbank_reference.py; 'raw' before and 'normalized' after removing the mean over time",
        "torchaudio": torchaudio.__version__,
        "samples": N,
        "frames": feat.shape[0],
        "rows": rows,
        "raw": [[round(float(v), 6) for v in raw[r]] for r in rows],
        "normalized": [[round(float(v), 6) for v in feat[r]] for r in rows],
    }
    with open(sys.argv[1], "w", encoding="utf-8") as f:
        json.dump(out, f)
        f.write("\n")


if __name__ == "__main__":
    main()
