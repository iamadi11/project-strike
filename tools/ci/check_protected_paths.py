#!/usr/bin/env python3
"""G0.protected-paths: fail if the change touches a path in quality/protected-paths.txt without owner approval.

The pattern list is read from the *base* branch, so a PR cannot un-protect a path by editing the list.
Owner approval: env STRIKE_OWNER_APPROVED=true (set by CI from the GitHub reviews API for $STRIKE_OWNER).
"""

from __future__ import annotations

import argparse
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import (base_ref, changed_paths, finish, glob_to_regex, head_ref, load_patterns, merge_base,  # noqa: E402
                    no_base, read_at, read_head)

LIST = "quality/protected-paths.txt"


def main(argv=None) -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--base")
    ap.add_argument("--head", help="judge this commit instead of the working tree")
    args = ap.parse_args(argv)
    what = "protected paths"
    base = base_ref(args.base)
    if not base:
        return no_base(what)
    head = head_ref(args.head)
    mb = merge_base(base, head)
    text = read_at(mb, LIST)
    if text is None:  # list didn't exist at base (bootstrap): use the head copy
        text = read_head(LIST, head) or ""
    regexes = [(p, glob_to_regex(p)) for p in load_patterns(text)]
    hits = [f"{path} (matches '{pat}')" for path in changed_paths(mb, head)
            for pat, rx in regexes if rx.match(path)]
    print(f"base={base} ({mb[:12]}), {len(regexes)} protected patterns")
    return finish(hits, what)


if __name__ == "__main__":
    sys.exit(main())
