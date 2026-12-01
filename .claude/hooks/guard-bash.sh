#!/usr/bin/env bash
# PreToolUse hook (Bash) — PROTECTED. Best-effort guard; CI and branch protection are the real enforcement.
# Blocks (exit 2): force-pushes, pushes to main/dev, --no-verify, branch-protection/ruleset/repo-settings API
# calls, secrets/variables changes, and shell writes (>, >>, tee, sed -i, perl -i, cp/mv/rm/truncate, git rm/mv)
# that target protected paths (allowed only with STRIKE_GOVERNANCE=1).
set -euo pipefail
ROOT="${CLAUDE_PROJECT_DIR:-$(git rev-parse --show-toplevel 2>/dev/null || pwd)}"
export STRIKE_HOOK_ROOT="$ROOT"
exec python3 -c '
import json, os, re, shlex, sys
root = os.environ["STRIKE_HOOK_ROOT"]
sys.path.insert(0, os.path.join(root, "tools", "ci"))
from common import glob_to_regex, load_patterns

def block(msg):
    print(f"BLOCKED by guard-bash: {msg}", file=sys.stderr)
    sys.exit(2)

data = json.load(sys.stdin)
cmd = ((data.get("tool_input") or {}).get("command") or "")
cwd = data.get("cwd") or root
flat = " ".join(cmd.split())
BRANCH = r"(?<![\w/.-])(?:refs/heads/)?(?:main|dev)(?![\w/.-])"

for seg in re.split(r"&&|\|\||;|\n", cmd):
    s = " ".join(seg.split())
    if re.search(r"\bgit\b.*\bpush\b", s):
        if re.search(r"(\s--force(-with-lease|-if-includes)?\b|\s-[a-zA-Z]*f\b|\s\+\S+)", s):
            block("force-push is never allowed")
        if re.search(r"\s--(mirror|all|delete)\b|\s-d\b", s):
            block("mirror/all/delete pushes are not allowed")
        if re.search(r":" + BRANCH, s) or re.search(r"\bpush\b(?:\s+-\S+)*\s+\S+\s+" + BRANCH, s):
            block("pushing to main/dev is not allowed — open a PR into dev")
        if re.search(r"\s--tags\b|refs/tags/|\bpush\b(?:\s+-\S+)*\s+\S+\s+tag\b", s):
            block("pushing tags is CI-only (release.yml creates rc/* and v* tags)")
if re.search(r"--no-verify\b", flat):
    block("--no-verify is not allowed")
if re.search(r"\bgh\s+api\b.*(protection|rulesets|/branches/[^ ]+/protection)", flat) or \
   re.search(r"\bgh\s+api\b.*-X\s*(PUT|PATCH|DELETE|POST)\b.*\brepos/[^/ ]+/[^/ ]+(\s|$)", flat):
    block("branch protection / repository settings are owner-only")
if re.search(r"\bgh\s+release\b", flat):
    block("GitHub Releases are published only by release.yml")
if re.search(r"\bgh\s+(repo\s+(edit|delete|rename|archive)|secret|variable\s+(set|delete)|ruleset)\b", flat):
    block("repository settings, secrets and variables are owner-only")
if re.search(r"tools/setup/protect_branches\.sh", flat):
    block("protect_branches.sh is run by the owner only (SETUP.md §4)")

if os.environ.get("STRIKE_GOVERNANCE") == "1":
    sys.exit(0)
try:
    pats = [glob_to_regex(p) for p in load_patterns(open(os.path.join(root, "quality", "protected-paths.txt"), encoding="utf-8").read())]
except OSError:
    block("quality/protected-paths.txt unreadable (fail closed)")

def protected(tok):
    t = tok.strip("\"\x27")
    if not t or t.startswith("-"):
        return False
    full = os.path.realpath(t if os.path.isabs(t) else os.path.join(cwd, t))
    rel = os.path.relpath(full, os.path.realpath(root))
    # rel + "/" catches whole directories (rm -rf .github) against dir/** patterns; "." is the repo root
    return not rel.startswith("..") and (rel == "." or any(p.match(rel) or p.match(rel + "/") for p in pats))

WRITERS = {"tee", "cp", "mv", "rm", "truncate", "install", "ln", "chmod", "touch", "dd"}
for seg in re.split(r"&&|\|\||;|\||\n", cmd):
    try:
        toks = shlex.split(seg, comments=True)
    except ValueError:
        toks = seg.split()
    for i, t in enumerate(toks):
        m = re.match(r"^\d*>>?(.*)$", t)
        if m:
            target = m.group(1) or (toks[i + 1] if i + 1 < len(toks) else "")
            if protected(target):
                block(f"shell redirect into protected path {target!r}")
    if not toks:
        continue
    words = [t for t in toks if not re.match(r"^\w+=", t)]
    if not words:
        continue
    prog = os.path.basename(words[0])
    args = words[1:]
    inplace = prog in ("sed", "perl", "gsed") and any(a.startswith(("-i", "-pi", "--in-place")) for a in args)
    if prog == "git" and args[:1] == ["-C"]:
        args = args[2:]
    gitw = prog == "git" and args[:1] and args[0] in ("rm", "mv", "checkout", "restore", "apply")
    if prog in WRITERS or inplace or gitw:
        for a in args:
            if protected(a):
                block(f"{prog} would modify protected path {a!r}")
sys.exit(0)
'
