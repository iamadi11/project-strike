#!/usr/bin/env python3
"""G0.test-integrity: no test removals, skips or ignores without owner approval.

Compared with the merge-base of the base branch, the change fails if it:
  * lowers the number of Rust tests (#[test], #[tokio::test], #[rstest], #[test_case]; proptest! cases
    carry #[test] and are counted the same way),
  * adds #[ignore], #[cfg(FALSE)] / cfg(any()) / cfg(not(all())), or `return;` as the first statement of a test,
  * removes a #[cfg(test)] module,
  * deletes a file under any tests/ directory,
  * changes .config/nextest.toml (filters / default-filter).

ponytail: both sides are counted by the same static scan. `cargo nextest list` would need the base commit
built as well (doubling PR CI time) and mixing nextest-at-head with static-at-base would compare different
things. Upgrade to nextest on both sides if static counting ever misses a real case.
"""

from __future__ import annotations

import argparse
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import base_ref, finish, files_at, git, merge_base, no_base, worktree_files  # noqa: E402

TEST_ATTR = re.compile(r"#\[\s*(?:[A-Za-z_][\w]*::)*(?:test|rstest|test_case)\s*(?:\]|\()")
IGNORE = re.compile(r"#\[\s*ignore\b")
DISABLED_CFG = re.compile(r"cfg\s*\(\s*(?:FALSE|any\s*\(\s*\)|not\s*\(\s*all\s*\(\s*\)\s*\))\s*\)")
CFG_TEST = re.compile(r"#\[\s*cfg\s*\(\s*test\s*\)\s*\]")
EARLY_RETURN = re.compile(
    r"#\[\s*(?:[\w]+::)*test[^\]]*\]\s*(?:#\[[^\]]*\]\s*)*(?:async\s+)?fn\s+\w+\s*\([^)]*\)[^{]*\{\s*return\s*;")
NEXTEST_CONFIG = ".config/nextest.toml"


def _strip_comments(src: str) -> str:
    src = re.sub(r"/\*.*?\*/", "", src, flags=re.S)
    return re.sub(r"//[^\n]*", "", src)


def scan(files: dict[str, str]) -> dict[str, int]:
    totals = {"tests": 0, "ignore": 0, "disabled_cfg": 0, "cfg_test": 0, "early_return": 0}
    for src in files.values():
        s = _strip_comments(src)
        totals["tests"] += len(TEST_ATTR.findall(s))
        totals["ignore"] += len(IGNORE.findall(s))
        totals["disabled_cfg"] += len(DISABLED_CFG.findall(s))
        totals["cfg_test"] += len(CFG_TEST.findall(s))
        totals["early_return"] += len(EARLY_RETURN.findall(s))
    return totals


def compare(old: dict[str, int], new: dict[str, int]) -> list[str]:
    out = []
    if new["tests"] < old["tests"]:
        out.append(f"test count dropped {old['tests']} -> {new['tests']}")
    if new["cfg_test"] < old["cfg_test"]:
        out.append(f"#[cfg(test)] modules removed {old['cfg_test']} -> {new['cfg_test']}")
    for key, label in (("ignore", "#[ignore]"), ("disabled_cfg", "disabling cfg (FALSE/any()/not(all()))"),
                       ("early_return", "`return;` at top of a test")):
        if new[key] > old[key]:
            out.append(f"new {label}: {old[key]} -> {new[key]}")
    return out


def deleted_test_files(mb: str) -> list[str]:
    out = git("diff", "--name-only", "--diff-filter=D", "--no-renames", mb).split()
    return [p for p in out if re.search(r"(^|/)tests/", p)]


def main(argv=None) -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--base")
    args = ap.parse_args(argv)
    what = "test integrity"
    base = base_ref(args.base)
    if not base:
        return no_base(what)
    mb = merge_base(base)
    old, new = scan(files_at(mb, ".rs")), scan(worktree_files(".rs"))
    violations = compare(old, new)
    violations += [f"deleted test file: {p}" for p in deleted_test_files(mb)]
    if git("diff", "--name-only", mb, "--", NEXTEST_CONFIG).strip() or (
            NEXTEST_CONFIG in git("ls-files", "--others", "--exclude-standard").split()):
        violations.append(f"{NEXTEST_CONFIG} changed (test filters)")
    print(f"base={base} ({mb[:12]}) tests {old['tests']} -> {new['tests']}")
    return finish(violations, what)


if __name__ == "__main__":
    sys.exit(main())
