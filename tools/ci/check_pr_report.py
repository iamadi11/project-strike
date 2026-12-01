#!/usr/bin/env python3
"""G0.pr-report: the PR body contains the filled report block from .github/PULL_REQUEST_TEMPLATE.md.

Body source: $GITHUB_EVENT_PATH (pull_request / pull_request_review event) or --body-file / $STRIKE_PR_BODY_FILE.
Each required section must exist between the report markers and contain real text (template comments,
blank lines and placeholders such as TODO/TBD/<...> don't count). "None"/"n/a" with a reason is fine.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import NOT_EXECUTED  # noqa: E402

START, END = "<!-- strike-report:start -->", "<!-- strike-report:end -->"
SECTIONS = ["Summary", "Contract", "Plan", "Tests added", "Commands and results", "Gates run",
            "Not executed", "Performance impact", "Risks"]
PLACEHOLDER = re.compile(r"^(?:todo|tbd|fill(?: me)?|\.\.\.|-|\*|<[^>]*>)$", re.I)


def load_body(body_file: str | None) -> str | None:
    path = body_file or os.environ.get("STRIKE_PR_BODY_FILE")
    if path:
        with open(path, encoding="utf-8") as fh:
            return fh.read()
    event = os.environ.get("GITHUB_EVENT_PATH")
    if event and os.path.exists(event):
        with open(event, encoding="utf-8") as fh:
            pr = json.load(fh).get("pull_request") or {}
        return pr.get("body") or ""
    return None


def check(body: str) -> list[str]:
    if START not in body or END not in body:
        return ["report block markers missing (copy the block from .github/PULL_REQUEST_TEMPLATE.md)"]
    block = body.split(START, 1)[1].split(END, 1)[0]
    block = re.sub(r"<!--.*?-->", "", block, flags=re.S)
    parts = re.split(r"^###\s+(.+?)\s*$", block, flags=re.M)
    found = {parts[i].strip().lower(): parts[i + 1] for i in range(1, len(parts) - 1, 2)}
    problems = []
    for name in SECTIONS:
        text = found.get(name.lower())
        if text is None:
            problems.append(f"section '### {name}' missing")
            continue
        lines = [ln.strip() for ln in text.splitlines() if ln.strip()]
        if not [ln for ln in lines if not PLACEHOLDER.match(ln.lstrip("-* ").strip() or ln)]:
            problems.append(f"section '### {name}' is empty or placeholder")
    return problems


def main(argv=None) -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--body-file")
    args = ap.parse_args(argv)
    body = load_body(args.body_file)
    if body is None:
        print("NOT EXECUTED: no PR body (no GITHUB_EVENT_PATH, --body-file or STRIKE_PR_BODY_FILE)", file=sys.stderr)
        return NOT_EXECUTED
    problems = check(body)
    for p in problems:
        print(f"  - {p}")
    print("PASS: PR report" if not problems else f"FAIL: PR report — {len(problems)} problem(s)")
    return 0 if not problems else 1


if __name__ == "__main__":
    sys.exit(main())
