#!/usr/bin/env python3
"""Idle-memory budget check for the Windows app (add-desktop-shell-and-native-preview 6.2a).

Starts the app with a fresh library holding one project with one clip, opens the project through `ove app open`,
waits for background tasks, idles, then reads the private working set (the "Memory" column of Task Manager) of
`ove-desktop.exe` and of the WebView2 processes it started. Exits 1 when a budget is exceeded. The default 15 s of
idle is past the app's 10 s park timeout (the preview closes its decoders and drops its prefetched frames), so this
measures the parked state, which is how an idle app stays; --idle 5 measures the state before it.

    python tools/idle-memory.py --app <ove-desktop.exe> --ove <ove.exe> --media <clip> \
        [--idle 15] [--app-budget 250] [--total-budget 300] [--json out.json]

Budgets (MB, 1 MB = 2^20 bytes):
  --app-budget    ove-desktop.exe alone. The product budget (openspec/config.yaml: idle RAM <= 250 MB with one project
                  open). Reference PC (Ryzen 9 5950X, RTX 4070), parked: 320x180 clip 104-112 MB, 3840x2160 clip
                  111-113 MB. Before the park timeout: 167 and 291 MB. It was 418 MB (320x180) before the shared
                  GPU device and the wgpu memory hints.
  --total-budget  ove-desktop.exe plus its WebView2 processes. A ratchet, not the product budget (measured parked:
                  216-225 MB; 264-268 MB before the park existed): WebView2 alone holds about 80 MB on Home and
                  110 MB with a project open (add-desktop-shell-and-native-preview design.md Results).

Windows only (uses PROCESS_MEMORY_COUNTERS_EX2, Windows 10 build 20348 / Windows 11 and later).
"""

import argparse
import ctypes
import ctypes.wintypes as wt
import json
import os
import subprocess
import sys
import tempfile
import time

MB = 1 << 20


class Counters(ctypes.Structure):
    _fields_ = [
        ("cb", wt.DWORD),
        ("PageFaultCount", wt.DWORD),
        ("PeakWorkingSetSize", ctypes.c_size_t),
        ("WorkingSetSize", ctypes.c_size_t),
        ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
        ("QuotaPagedPoolUsage", ctypes.c_size_t),
        ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
        ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
        ("PagefileUsage", ctypes.c_size_t),
        ("PeakPagefileUsage", ctypes.c_size_t),
        ("PrivateUsage", ctypes.c_size_t),
        ("PrivateWorkingSetSize", ctypes.c_size_t),
        ("SharedCommitUsage", ctypes.c_ulonglong),
    ]


def memory(pid):
    """(working set, private working set, private bytes) of a process, in bytes."""
    k32 = ctypes.WinDLL("kernel32", use_last_error=True)
    psapi = ctypes.WinDLL("psapi", use_last_error=True)
    k32.OpenProcess.restype = wt.HANDLE
    h = k32.OpenProcess(0x1000, False, pid)  # PROCESS_QUERY_LIMITED_INFORMATION
    if not h:
        raise OSError(ctypes.get_last_error(), f"cannot open process {pid}")
    try:
        c = Counters()
        c.cb = ctypes.sizeof(c)
        if not psapi.GetProcessMemoryInfo(h, ctypes.byref(c), c.cb):
            raise OSError(ctypes.get_last_error(), f"cannot read the memory of process {pid}")
        return c.WorkingSetSize, c.PrivateWorkingSetSize, c.PrivateUsage
    finally:
        k32.CloseHandle(h)


def process_tree(root):
    """[(pid, name)] of `root` and all its descendants."""
    out = subprocess.run(
        ["powershell", "-NoProfile", "-Command",
         "Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,Name | ConvertTo-Json -Compress"],
        capture_output=True, text=True, check=True).stdout
    procs = json.loads(out)
    children = {}
    for p in procs:
        children.setdefault(p["ParentProcessId"], []).append(p)
    found, stack = [(root, "ove-desktop.exe")], [root]
    while stack:
        for c in children.get(stack.pop(), []):
            found.append((c["ProcessId"], c["Name"]))
            stack.append(c["ProcessId"])
    return found


def run(cmd, env):
    r = subprocess.run(cmd, env=env, capture_output=True, text=True, timeout=300)
    if r.returncode:
        sys.exit(f"{' '.join(cmd)} failed ({r.returncode}):\n{r.stdout}\n{r.stderr}")


def open_project(ove, env, background=False):
    """Opens the project in the app and waits until its timeline is loaded for playback (the window may still be
    loading when the control link appears, so the request is repeated every 5 s, for up to 60 s)."""
    deadline = time.time() + 60
    while time.time() < deadline:
        run([ove, "app", "open", "Idle memory"] + (["--background"] if background else []), env)
        for _ in range(25):
            r = subprocess.run([ove, "app", "context", "--json"], env=env, capture_output=True, text=True, timeout=60)
            if r.returncode == 0:
                ctx = json.loads(r.stdout)
                # With no window nothing asks the engine to show the timeline: the open project is enough.
                if (ctx.get("project") or {}).get("name") == "Idle memory" and (background or ctx.get("playback", {}).get("hasMedia")):
                    return
            time.sleep(0.2)
    sys.exit("the app did not open the project's timeline within 60 s")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--app", required=True, help="ove-desktop.exe (release build)")
    ap.add_argument("--ove", required=True, help="ove.exe, the command line shipped with the app")
    ap.add_argument("--media", required=True, help="the clip the project holds")
    ap.add_argument("--idle", type=float, default=15, help="seconds to idle after the project opened")
    ap.add_argument("--app-budget", type=float, default=250)
    ap.add_argument("--total-budget", type=float, default=300)
    ap.add_argument("--json", help="write the measurements here")
    ap.add_argument("--background", action="store_true", help="no window: background mode (budget 120 MB)")
    ap.add_argument("--close-window", action="store_true",
                    help="with --background: start with the window, open the project there, then close the window")
    args = ap.parse_args()

    work = tempfile.mkdtemp(prefix="ove-idle-memory-")
    library = os.path.join(work, "library")
    os.makedirs(library)
    env = dict(os.environ, OVE_LIBRARY=library, OVE_CONFIG_DIR=os.path.join(work, "config"))
    if args.background:
        os.makedirs(env["OVE_CONFIG_DIR"], exist_ok=True)
        with open(os.path.join(env["OVE_CONFIG_DIR"], "preferences.json"), "w", encoding="utf-8") as f:
            json.dump({"version": 1, "backgroundMode": True, "backgroundNoticeShown": True, "webStorageMigrated": True}, f)
        if args.app_budget == 250:
            args.app_budget = 120
    run([args.ove, "project", "create", "Idle memory"], env)
    run([args.ove, "media", "add", "Idle memory", os.path.abspath(args.media)], env)

    headless = args.background and not args.close_window
    app = subprocess.Popen([args.app] + (["--background"] if headless else []), env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        deadline = time.time() + 60
        while not os.path.exists(os.path.join(library, ".ove-control.json")):
            if app.poll() is not None:
                sys.exit(f"the app exited with code {app.returncode} before it started")
            if time.time() > deadline:
                sys.exit("the app did not publish its control link within 60 s")
            time.sleep(0.2)
        open_project(args.ove, env, headless)
        run([args.ove, "tasks", "wait"], env)
        if args.close_window:
            # The person closes the window: the web view goes, the app and the open project stay.
            subprocess.run(["powershell", "-NoProfile", "-Command",
                            f"(Get-Process -Id {app.pid}).CloseMainWindow() | Out-Null"], check=True)
            time.sleep(3)
            if app.poll() is not None:
                sys.exit("the app quit when its window closed")
        time.sleep(args.idle)
        rows = []
        for pid, name in process_tree(app.pid):
            try:
                ws, private_ws, private_bytes = memory(pid)
            except OSError:
                continue  # a process that ended meanwhile
            rows.append({"pid": pid, "name": name, "ws": ws / MB, "privateWs": private_ws / MB,
                         "privateBytes": private_bytes / MB})
    finally:
        subprocess.run(["taskkill", "/T", "/F", "/PID", str(app.pid)], capture_output=True)

    own = rows[0]
    webview = [r for r in rows[1:] if r["name"].lower() == "msedgewebview2.exe"]
    total = own["privateWs"] + sum(r["privateWs"] for r in webview)
    result = {
        "media": args.media,
        "idleSeconds": args.idle,
        "background": args.background,
        "closedWindow": args.close_window,
        "appPrivateWsMb": round(own["privateWs"], 1),
        "appWsMb": round(own["ws"], 1),
        "appPrivateBytesMb": round(own["privateBytes"], 1),
        "webviewProcesses": len(webview),
        "webviewPrivateWsMb": round(sum(r["privateWs"] for r in webview), 1),
        "totalPrivateWsMb": round(total, 1),
        "appBudgetMb": args.app_budget,
        "totalBudgetMb": args.total_budget,
        "processes": rows,
    }
    if args.json:
        with open(args.json, "w", encoding="utf-8") as f:
            json.dump(result, f, indent=1)
    print(f"ove-desktop.exe: private working set {own['privateWs']:.0f} MB (working set {own['ws']:.0f} MB, private "
          f"bytes {own['privateBytes']:.0f} MB); budget {args.app_budget:.0f} MB")
    print(f"WebView2 ({len(webview)} processes): private working set {result['webviewPrivateWsMb']:.0f} MB")
    print(f"together: {total:.0f} MB; ratchet {args.total_budget:.0f} MB")
    failed = []
    if own["privateWs"] > args.app_budget:
        failed.append(f"ove-desktop.exe uses {own['privateWs']:.0f} MB, over its {args.app_budget:.0f} MB budget")
    if args.background and webview:
        failed.append(f"{len(webview)} WebView2 processes run with no window")
    if total > args.total_budget:
        failed.append(f"the app and WebView2 use {total:.0f} MB, over the {args.total_budget:.0f} MB ratchet")
    if failed:
        sys.exit("FAILED: " + "; ".join(failed))
    print("idle memory within budget")


if __name__ == "__main__":
    main()
