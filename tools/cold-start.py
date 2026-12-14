#!/usr/bin/env python3
"""Cold start of the app: process start to its `ui ready` log line (add-desktop-shell-and-native-preview 4.5,
add-preferences-i18n-and-keymaps 8.3, extend-export-formats-and-queue 7.3). The method the Windows numbers in the
design.md Results were measured with, as a script, so that macOS and later runs measure the same thing.

    python3 tools/cold-start.py --app <app executable> [--runs 7] [--budget 1500] [--json out.json]

Each run starts the app with a fresh, empty library and settings folder (so no project and no window state carry
over), waits for `ui ready` on its log output, and ends the app. The first run warms the operating system's file
cache and is reported but not counted, as in the earlier Results. Exits 1 when the median is over the budget.
On macOS --app is the executable inside the bundle (OpenVideoEditor.app/Contents/MacOS/ove-desktop).
"""

import argparse
import json
import os
import statistics
import subprocess
import sys
import tempfile
import threading
import time


def one_run(app, timeout):
    """Milliseconds from starting `app` to its `ui ready` log line."""
    work = tempfile.mkdtemp(prefix="ove-cold-start-")
    env = dict(os.environ, OVE_LIBRARY=os.path.join(work, "library"), OVE_CONFIG_DIR=os.path.join(work, "config"))
    os.makedirs(env["OVE_LIBRARY"])
    ready = threading.Event()
    t0 = time.perf_counter()
    p = subprocess.Popen([app], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, errors="replace")
    seen = {}

    def read():
        for line in p.stderr:
            if "ui ready" in line and not ready.is_set():
                seen["ms"] = (time.perf_counter() - t0) * 1000
                ready.set()

    reader = threading.Thread(target=read, daemon=True)
    reader.start()
    try:
        if not ready.wait(timeout):
            code = p.poll()
            raise SystemExit(f"no `ui ready` within {timeout} s" + (f" (the app exited with {code})" if code is not None else ""))
    finally:
        p.terminate()
        try:
            p.wait(10)
        except subprocess.TimeoutExpired:
            p.kill()
            p.wait()
    return seen["ms"]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--app", required=True, help="the app's executable (release build)")
    ap.add_argument("--runs", type=int, default=7, help="counted runs, after one warm-up run")
    ap.add_argument("--budget", type=float, default=1500, help="milliseconds, for the median")
    ap.add_argument("--timeout", type=float, default=60)
    ap.add_argument("--json", help="write the measurements here")
    args = ap.parse_args()
    warm = one_run(args.app, args.timeout)
    times = []
    for _ in range(args.runs):
        time.sleep(1)
        times.append(one_run(args.app, args.timeout))
    median = statistics.median(times)
    result = {"warmupMs": round(warm), "runsMs": [round(t) for t in times], "medianMs": round(median),
              "minMs": round(min(times)), "maxMs": round(max(times)), "budgetMs": args.budget}
    if args.json:
        with open(args.json, "w", encoding="utf-8") as f:
            json.dump(result, f, indent=1)
    print(f"cold start to `ui ready`: {', '.join(str(round(t)) for t in times)} ms (warm-up {warm:.0f} ms); "
          f"median {median:.0f} ms; budget {args.budget:.0f} ms")
    if median > args.budget:
        sys.exit(f"FAILED: median {median:.0f} ms is over the {args.budget:.0f} ms budget")


if __name__ == "__main__":
    main()
