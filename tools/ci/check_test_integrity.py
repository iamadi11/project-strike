#!/usr/bin/env python3
"""G0.test-integrity: no test removals, skips, ignores or new warning suppressions without owner approval.

Compared with the merge-base of the base branch, the change fails if it:
  * removes a Rust test by name (#[test], #[tokio::test], #[rstest], #[test_case]; proptest! cases carry #[test]),
    or lowers the total test count,
  * adds #[ignore] / #[cfg_attr(.., ignore)], a disabling cfg (FALSE, any(), not(all()), not(test), miri,
    feature = "never"...) or `return;` as the first statement of a test,
  * removes a #[cfg(test)] module or deletes a file under any tests/ directory,
  * changes .config/nextest.toml (filters / default-filter),
  * adds lint suppressions (#[allow(..)], #![allow(..)], #[expect(..)]) or changes any [lints] / [workspace.lints]
    table in a Cargo.toml (AGENTS.md §4: no suppression without an owner-approved exception).

`--head SHA` judges a commit (CI governance job); default is the working tree.

ponytail: both sides use the same static scan. `cargo nextest list` would need the base commit built too
(doubling PR CI time); the real head test count is checked against baselines by tools/ci/check_test_count.py
in `just test-unit`. Known residual gap: deleting a `mod x;` declaration orphans its tests without lowering
the static count — the reviewer checklist covers it.
"""

from __future__ import annotations

import argparse
import os
import re
import sys
from collections import Counter

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import (base_ref, changed_paths, deleted_paths, files_at, finish, head_files, head_ref,  # noqa: E402
                    merge_base, no_base)

TEST_ATTR = re.compile(r"#\[\s*(?:[A-Za-z_]\w*::)*(?:test|rstest|test_case)\s*(?:\]|\()")
TEST_NAME = re.compile(
    r"#\[\s*(?:[A-Za-z_]\w*::)*(?:test|rstest|test_case)\b[^\]]*\]\s*(?:#\[[^\]]*\]\s*)*(?:pub\s+)?(?:async\s+)?fn\s+(\w+)")
IGNORE = re.compile(r"#\[\s*ignore\b|cfg_attr\s*\([^\]]*\bignore\b")
DISABLED_CFG = re.compile(
    r"cfg\s*\(\s*(?:FALSE|false|miri|any\s*\(\s*\)|not\s*\(\s*(?:all\s*\(\s*\)|test)\s*\)|feature\s*=\s*\"[^\"]*\")\s*\)")
CFG_TEST = re.compile(r"#\[\s*cfg\s*\(\s*test\s*\)\s*\]")
EARLY_RETURN = re.compile(
    r"#\[\s*(?:\w+::)*test[^\]]*\]\s*(?:#\[[^\]]*\]\s*)*(?:async\s+)?fn\s+\w+\s*\([^)]*\)[^{]*\{\s*return\s*;")
SUPPRESS = re.compile(r"#!?\[\s*(?:allow|expect)\s*\(")
LINTS_TABLE = re.compile(r"^\[(?:workspace\.)?lints(?:\.[^\]]*)?\][^\[]*", re.M)
NEXTEST_CONFIG = ".config/nextest.toml"


def _strip_comments(src: str) -> str:
    src = re.sub(r"/\*.*?\*/", "", src, flags=re.S)
    return re.sub(r"//[^\n]*", "", src)


def scan(files: dict[str, str]) -> dict:
    totals = {"tests": 0, "ignore": 0, "disabled_cfg": 0, "cfg_test": 0, "early_return": 0, "suppress": 0,
              "names": Counter()}
    for src in files.values():
        s = _strip_comments(src)
        totals["tests"] += len(TEST_ATTR.findall(s))
        totals["names"].update(TEST_NAME.findall(s))
        totals["ignore"] += len(IGNORE.findall(s))
        totals["disabled_cfg"] += len(DISABLED_CFG.findall(s))
        totals["cfg_test"] += len(CFG_TEST.findall(s))
        totals["early_return"] += len(EARLY_RETURN.findall(s))
        totals["suppress"] += len(SUPPRESS.findall(s))
    return totals


def lints_tables(manifests: dict[str, str]) -> dict[str, str]:
    return {path: "".join(m.strip() + "\n" for m in LINTS_TABLE.findall(text))
            for path, text in manifests.items() if path.endswith("Cargo.toml")}


def compare(old: dict, new: dict) -> list[str]:
    out = []
    if new["tests"] < old["tests"]:
        out.append(f"test count dropped {old['tests']} -> {new['tests']}")
    gone = sorted((old["names"] - new["names"]).elements())
    if gone:
        out.append(f"tests removed or renamed: {', '.join(gone[:20])}")
    if new["cfg_test"] < old["cfg_test"]:
        out.append(f"#[cfg(test)] modules removed {old['cfg_test']} -> {new['cfg_test']}")
    for key, label in (("ignore", "#[ignore] / cfg_attr(.., ignore)"),
                       ("disabled_cfg", "disabling cfg (FALSE/any()/not(all())/not(test)/miri/feature=..)"),
                       ("early_return", "`return;` at top of a test"),
                       ("suppress", "lint suppression #[allow]/#[expect]")):
        if new[key] > old[key]:
            out.append(f"new {label}: {old[key]} -> {new[key]}")
    return out


def main(argv=None) -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--base")
    ap.add_argument("--head", help="judge this commit instead of the working tree")
    args = ap.parse_args(argv)
    what = "test integrity"
    base = base_ref(args.base)
    if not base:
        return no_base(what)
    head = head_ref(args.head)
    mb = merge_base(base, head)
    old, new = scan(files_at(mb, ".rs")), scan(head_files(".rs", head))
    violations = compare(old, new)
    violations += [f"deleted test file: {p}" for p in deleted_paths(mb, head) if re.search(r"(^|/)tests/", p)]
    if NEXTEST_CONFIG in changed_paths(mb, head):
        violations.append(f"{NEXTEST_CONFIG} changed (test filters)")
    old_l, new_l = lints_tables(files_at(mb, "Cargo.toml")), lints_tables(head_files("Cargo.toml", head))
    for path in sorted(set(old_l) | set(new_l)):
        if path in old_l and old_l[path] != new_l.get(path, ""):
            violations.append(f"lint table changed in {path}")
        elif path not in old_l and new_l[path] not in ("", "[lints]\nworkspace = true\n"):
            violations.append(f"new manifest {path} defines its own lint table (crates should use `[lints] workspace = true`)")
    print(f"base={base} ({mb[:12]}) head={head or 'worktree'} tests {old['tests']} -> {new['tests']}")
    return finish(violations, what)


if __name__ == "__main__":
    sys.exit(main())
