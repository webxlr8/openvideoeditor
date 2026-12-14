#!/usr/bin/env python3
"""Recount STATUS.md from the OpenSpec task lists.

Everything below the marker line in STATUS.md is rewritten: a table of every change (tasks done and open, with a
status mark) and the list of every open task. The part above the marker is written by hand and left as it is.

    python tools/status.py          # rewrite STATUS.md
    python tools/status.py --check  # exit 1 if STATUS.md is out of date (for CI)
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
STATUS = ROOT / "STATUS.md"
MARKER = "<!-- Generated below by tools/status.py: do not edit by hand. -->"
TASK = re.compile(r"\s*- \[( |x|X)\] (.*)")


def read_tasks(path: Path):
    """(done count, open task texts) of one tasks.md; wrapped lines are joined."""
    lines = path.read_text(encoding="utf-8").splitlines()
    done, open_ = 0, []
    for i, line in enumerate(lines):
        m = TASK.match(line)
        if not m:
            continue
        if m.group(1) != " ":
            done += 1
            continue
        text = m.group(2)
        j = i + 1
        while j < len(lines) and lines[j].startswith("  ") and not TASK.match(lines[j]):
            text += " " + lines[j].strip()
            j += 1
        text = re.sub(r"\s+", " ", text)
        if len(text) > 200:
            text = text[:200].rsplit(" ", 1)[0] + " …"
        open_.append(text)
    return done, open_


ACRONYMS = {"ai": "AI", "cli": "CLI", "mcp": "MCP", "gpu": "GPU"}


def title(change: str) -> str:
    """`add-agent-cli-and-mcp` → "Agent CLI and MCP"; other verbs stay ("Harden for alpha")."""
    words = change.split("-")
    if words[0] == "add" and len(words) > 1:
        words = words[1:]
    words = [ACRONYMS.get(w, w) for w in words]
    words[0] = words[0][:1].upper() + words[0][1:]
    return " ".join(words)


def mark(done: int, open_: int) -> str:
    if open_ == 0:
        return "✅"
    if done == 0:
        return "⬜"
    return "🟡"


def generated() -> str:
    rows, details = [], []
    total_done = total_open = 0
    for path in sorted((ROOT / "openspec" / "changes").glob("*/tasks.md")):
        change = path.parent.name
        if change == "archive":
            continue
        done, open_ = read_tasks(path)
        total_done += done
        total_open += len(open_)
        rows.append(f"| {mark(done, len(open_))} | {title(change)} | `{change}` | {done} | {len(open_)} |")
        if open_:
            details.append(f"#### {title(change)} (`{change}`)\n")
            details += [f"- [ ] {t}" for t in open_]
            details.append("")
    out = [
        MARKER,
        "",
        f"Tasks across all changes: **{total_done} done**, **{total_open} open**.",
        "",
        "| | Feature area | Change | Done | Open |",
        "| --- | --- | --- | ---: | ---: |",
        *rows,
        "",
        "Many open tasks are hands-on checks in the built app \"on macOS and Windows\": they wait for a Mac. Changes",
        "marked ⬜ are planned (proposal, design and tasks written) but not started.",
        "",
        "## Every open task",
        "",
        *details,
    ]
    return "\n".join(out).rstrip() + "\n"


def main() -> int:
    text = STATUS.read_text(encoding="utf-8") if STATUS.exists() else MARKER + "\n"
    head = text.split(MARKER, 1)[0]
    new = head + generated()
    if "--check" in sys.argv:
        if new != text:
            print("STATUS.md is out of date: run python tools/status.py", file=sys.stderr)
            return 1
        return 0
    # open() rather than write_text(newline=...), which needs Python 3.10; macOS ships 3.9.
    with STATUS.open("w", encoding="utf-8", newline="\n") as f:
        f.write(new)
    print(f"wrote {STATUS.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
