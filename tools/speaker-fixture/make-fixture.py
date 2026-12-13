#!/usr/bin/env python3
"""Builds the speaker-detection fixtures (add-speakers-and-caption-tools tasks 1.2 and 1.3) on macOS with the speech
voices built into macOS (`say`). The macOS counterpart of make-fixture.ps1: the same seeded sentences, turns, pauses
and reference format; only the voices differ. Nothing is downloaded; the media are not committed.

    python3 tools/speaker-fixture/make-fixture.py --out <folder>

Writes, as 16 kHz mono 16-bit WAV with a reference JSON next to each (one entry per sentence: where the voice is
audible, and who speaks):
  two-speakers.wav  about 10 minutes, two voices taking turns of one to four sentences (the DER fixture);
  file-a.wav        voices A and B;   file-b.wav  voices A and C;   file-c.wav  voice A alone (the cross-file set).
Voices: A = Daniel, B = Samantha, C = Moira (Karen is too close to Samantha: the cross-file test merged them).
"""

import argparse
import array
import json
import os
import subprocess
import sys
import tempfile
import wave

VOICES = {"A": "Daniel", "B": "Samantha", "C": "Moira"}
RATE = 16000

SUBJECTS = ["The team", "Our editor", "A good story", "The camera", "This project", "The audience", "Every interview",
            "The first cut", "Our producer", "The sound engineer", "A short film", "The last scene"]
VERBS = ["needs", "deserves", "keeps", "finds", "shows", "changes", "brings", "wants", "misses", "follows"]
OBJECTS = ["more time in the edit", "a clear beginning", "better light in the morning", "the right music",
           "a quiet room", "honest answers", "a strong ending", "fewer cuts", "the wide shot", "a second take",
           "warm colours", "the original plan"]
TAILS = ["before the deadline.", "every single week.", "when the budget allows it.", "and everyone can see that.",
         "more than we expected.", "after the long weekend.", "in almost every case.", "without any doubt."]

seed = 20261202


def next_random(n):
    global seed
    seed = (seed * 1103515245 + 12345) % 2147483648
    return seed % n


def sentence():
    s = SUBJECTS[next_random(len(SUBJECTS))]
    v = VERBS[next_random(len(VERBS))]
    o = OBJECTS[next_random(len(OBJECTS))]
    t = TAILS[next_random(len(TAILS))]
    return f"{s} {v} {o} {t}"


def speak(voice, text, rate, work):
    """16 kHz mono 16-bit samples of `text`. `rate` is the Windows script's -2..2, as words per minute around 175."""
    out = os.path.join(work, "s.wav")
    subprocess.run(["say", "-v", voice, "-r", str(175 + 15 * rate), "--file-format=WAVE",
                    f"--data-format=LEI16@{RATE}", "-o", out, text], check=True)
    with wave.open(out, "rb") as w:
        if (w.getframerate(), w.getnchannels(), w.getsampwidth()) != (RATE, 1, 2):
            sys.exit(f"say wrote {w.getframerate()} Hz, {w.getnchannels()} channels, {8 * w.getsampwidth()} bit")
        samples = array.array("h")
        samples.frombytes(w.readframes(w.getnframes()))
    return samples


def build(out_dir, name, turns, work):
    """One file from turns (voice key, sentence count). Pauses between turns 0.3-1.0 s, between sentences 0.2 s."""
    pcm = array.array("h")
    ref = []
    for v, n in turns:
        pause = 0.3 + next_random(8) * 0.1
        pcm.extend([0] * int(pause * RATE))
        for k in range(n):
            if k > 0:
                pcm.extend([0] * 3200)
            samples = speak(VOICES[v], sentence(), next_random(5) - 2, work)
            # The reference marks where the voice is audible: the synthesiser's own silence at both ends is left out.
            loud = [i for i, s in enumerate(samples) if abs(s) > 300]
            if loud:
                ref.append({"start": round((len(pcm) + loud[0]) / RATE, 3),
                            "end": round((len(pcm) + loud[-1] + 1) / RATE, 3), "speaker": v})
            pcm.extend(samples)
    pcm.extend([0] * RATE)
    with wave.open(os.path.join(out_dir, f"{name}.wav"), "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(pcm.tobytes())
    with open(os.path.join(out_dir, f"{name}.json"), "w", encoding="utf-8") as f:
        json.dump({"file": f"{name}.wav", "voices": VOICES, "turns": ref}, f, indent=2)
    print(f"{name}: {len(pcm) / RATE:.1f} s, {len(ref)} sentences")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", required=True)
    args = ap.parse_args()
    if sys.platform != "darwin":
        sys.exit("make-fixture.py uses the macOS voices; on Windows run make-fixture.ps1")
    os.makedirs(args.out, exist_ok=True)
    with tempfile.TemporaryDirectory() as work:
        turns, who = [], "A"
        for _ in range(58):
            turns.append((who, 1 + next_random(4)))
            who = "B" if who == "A" else "A"
        build(args.out, "two-speakers", turns, work)
        build(args.out, "file-a", [("A", 3), ("B", 2), ("A", 2), ("B", 3), ("A", 2)], work)
        build(args.out, "file-b", [("C", 3), ("A", 2), ("C", 2), ("A", 3)], work)
        build(args.out, "file-c", [("A", 4), ("A", 3)], work)


if __name__ == "__main__":
    main()
