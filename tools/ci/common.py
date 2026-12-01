"""Shared helpers for tools/ci scripts (stdlib only)."""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys

NOT_EXECUTED = 78  # exit code meaning "could not run" -> gate status not_executed (counts as fail)


def git(*args: str, check: bool = True) -> str:
    # core.quotePath=false + -z (where used) so non-ASCII / space-containing paths are never mangled or quoted.
    res = subprocess.run(["git", "-c", "core.quotePath=false", *args], capture_output=True, text=True)
    if check and res.returncode != 0:
        raise RuntimeError(f"git {' '.join(args)} failed: {res.stderr.strip()}")
    return res.stdout


def _z(out: str) -> list[str]:
    return [p for p in out.split("\0") if p]


def ref_exists(ref: str) -> bool:
    return subprocess.run(["git", "rev-parse", "--verify", "--quiet", ref + "^{commit}"],
                          capture_output=True).returncode == 0


def base_ref(cli_base: str | None = None) -> str | None:
    """Base to compare against: --base, $STRIKE_BASE_REF, origin/$GITHUB_BASE_REF, else origin/dev, dev."""
    candidates = [cli_base, os.environ.get("STRIKE_BASE_REF")]
    if os.environ.get("GITHUB_BASE_REF"):
        candidates.append("origin/" + os.environ["GITHUB_BASE_REF"])
    candidates += ["origin/dev", "dev"]
    for c in candidates:
        if c and ref_exists(c):
            return c
    return None


def head_ref(cli_head: str | None = None) -> str | None:
    """Commit to judge. None = the working tree (local use). CI's governance job passes the PR head SHA
    so the base copy of these scripts judges the PR as data, without executing any of its code."""
    head = cli_head or os.environ.get("STRIKE_HEAD_REF")
    if head and not ref_exists(head):
        raise SystemExit(f"head ref {head!r} not found")
    return head or None


def merge_base(base: str, head: str | None = None) -> str:
    return git("merge-base", base, head or "HEAD").strip()


def changed_paths(base_sha: str, head: str | None = None) -> list[str]:
    """Paths changed between base and head (or the working tree incl. uncommitted + untracked files)."""
    if head:
        return sorted(set(_z(git("diff", "-z", "--name-only", "--no-renames", base_sha, head))))
    out = set(_z(git("diff", "-z", "--name-only", "--no-renames", base_sha)))
    out |= set(_z(git("ls-files", "-z", "--others", "--exclude-standard")))
    return sorted(out)


def deleted_paths(base_sha: str, head: str | None = None) -> list[str]:
    return _z(git("diff", "-z", "--name-only", "--diff-filter=D", "--no-renames", base_sha, *([head] if head else [])))


def read_at(ref: str, path: str) -> str | None:
    res = subprocess.run(["git", "show", f"{ref}:{path}"], capture_output=True, text=True)
    return res.stdout if res.returncode == 0 else None


def read_head(path: str, head: str | None) -> str | None:
    if head:
        return read_at(head, path)
    try:
        with open(path, encoding="utf-8") as fh:
            return fh.read()
    except OSError:
        return None


def files_at(ref: str, suffix: str) -> dict[str, str]:
    """All files ending in `suffix` at `ref`, read with one `git cat-file --batch` call."""
    entries = []
    for rec in _z(git("ls-tree", "-r", "-z", ref)):
        meta, path = rec.split("\t", 1)
        _mode, kind, sha = meta.split()
        if kind == "blob" and path.endswith(suffix):
            entries.append((path, sha))
    if not entries:
        return {}
    proc = subprocess.run(["git", "cat-file", "--batch"], input="".join(s + "\n" for _, s in entries).encode(),
                          capture_output=True, check=True)
    data, out, i = proc.stdout, {}, 0
    for path, _sha in entries:
        nl = data.index(b"\n", i)
        size = int(data[i:nl].split()[2])
        out[path] = data[nl + 1: nl + 1 + size].decode("utf-8", "replace")
        i = nl + 1 + size + 1
    return out


def worktree_files(suffix: str) -> dict[str, str]:
    out = {}
    for path in _z(git("ls-files", "-z", "--cached", "--others", "--exclude-standard")):
        if path.endswith(suffix) and os.path.isfile(path):
            with open(path, encoding="utf-8", errors="replace") as fh:
                out[path] = fh.read()
    return out


def head_files(suffix: str, head: str | None) -> dict[str, str]:
    return files_at(head, suffix) if head else worktree_files(suffix)


def owner_approved() -> bool:
    """Set by CI from the GitHub reviews API (latest review by $STRIKE_OWNER is APPROVED on head SHA)."""
    return os.environ.get("STRIKE_OWNER_APPROVED", "").strip().lower() == "true"


def glob_to_regex(pattern: str) -> re.Pattern:
    """Shell-style glob where '**' crosses directories and '*'/'?' do not."""
    out, i = [], 0
    while i < len(pattern):
        if pattern.startswith("**/", i):
            out.append("(?:.*/)?")
            i += 3
        elif pattern.startswith("**", i):
            out.append(".*")
            i += 2
        elif pattern[i] == "*":
            out.append("[^/]*")
            i += 1
        elif pattern[i] == "?":
            out.append("[^/]")
            i += 1
        else:
            out.append(re.escape(pattern[i]))
            i += 1
    return re.compile("^" + "".join(out) + "$")


def load_patterns(text: str) -> list[str]:
    return [ln.strip() for ln in text.splitlines() if ln.strip() and not ln.strip().startswith("#")]


def finish(violations: list[str], what: str) -> int:
    """Print result; violations fail unless the owner approved. Returns exit code."""
    if not violations:
        print(f"PASS: {what}")
        return 0
    for v in violations:
        print(f"  - {v}")
    if owner_approved():
        print(f"PASS (owner approved): {what} — {len(violations)} finding(s) accepted by owner review")
        return 0
    print(f"FAIL: {what} — {len(violations)} finding(s); needs owner approval (STRIKE_OWNER_APPROVED)")
    return 1


def no_base(what: str) -> int:
    print(f"NOT EXECUTED: {what} — no base ref found (set STRIKE_BASE_REF or fetch origin/dev)", file=sys.stderr)
    return NOT_EXECUTED


def dump_json(obj, path: str) -> None:
    os.makedirs(os.path.dirname(path) or ".", exist_ok=True)
    with open(path, "w", encoding="utf-8") as fh:
        json.dump(obj, fh, indent=2)
        fh.write("\n")
