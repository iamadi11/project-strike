#!/usr/bin/env bash
# PreToolUse hook (Edit|Write|MultiEdit|NotebookEdit) — PROTECTED.
# Blocks edits to paths in quality/protected-paths.txt (exit 2) unless STRIKE_GOVERNANCE=1, which only
# `./strike propose-governance` sets. CI (G0.protected-paths + CODEOWNERS) still requires owner approval.
set -euo pipefail
[ "${STRIKE_GOVERNANCE:-}" = "1" ] && exit 0
ROOT="${CLAUDE_PROJECT_DIR:-$(git rev-parse --show-toplevel 2>/dev/null || pwd)}"
export STRIKE_HOOK_ROOT="$ROOT"
exec python3 -c '
import json, os, sys
root = os.environ["STRIKE_HOOK_ROOT"]
sys.path.insert(0, os.path.join(root, "tools", "ci"))
from common import glob_to_regex, load_patterns
data = json.load(sys.stdin)
ti = data.get("tool_input") or {}
path = ti.get("file_path") or ti.get("notebook_path") or ""
if not path:
    sys.exit(0)
full = os.path.realpath(path if os.path.isabs(path) else os.path.join(data.get("cwd") or root, path))
rel = os.path.relpath(full, os.path.realpath(root))
if rel.startswith(".."):
    sys.exit(0)  # outside the repo
try:
    patterns = load_patterns(open(os.path.join(root, "quality", "protected-paths.txt"), encoding="utf-8").read())
except OSError:
    print("protect-paths: quality/protected-paths.txt unreadable — blocking (fail closed)", file=sys.stderr)
    sys.exit(2)
for pat in patterns:
    if glob_to_regex(pat).match(rel):
        print(f"BLOCKED: {rel} is a protected governance file (matches {pat!r} in quality/protected-paths.txt). "
              "Changes need owner approval: use ./strike propose-governance \"<change>\" to draft a PR.", file=sys.stderr)
        sys.exit(2)
sys.exit(0)
'
