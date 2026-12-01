#!/usr/bin/env python3
"""Decide whether the owner approved a PR's current head. Prints "true" or "false".

    gh api --paginate --slurp repos/OWNER/REPO/pulls/N/reviews | python3 tools/ci/owner_approval.py --owner LOGIN --head-sha SHA

Approved <=> the owner's latest decisive review (APPROVED / CHANGES_REQUESTED / DISMISSED; COMMENTED is
ignored) is APPROVED *and* was made on the head SHA. Any later push makes the approval stale (matches
"dismiss stale approvals" branch protection). No owner configured => false (fail closed).
"""

from __future__ import annotations

import argparse
import json
import sys

DECISIVE = {"APPROVED", "CHANGES_REQUESTED", "DISMISSED"}


def approved(reviews: list, owner: str, head_sha: str) -> bool:
    if not owner or not head_sha:
        return False
    flat = [r for page in reviews for r in (page if isinstance(page, list) else [page])]
    mine = [r for r in flat if (r.get("user") or {}).get("login", "").lower() == owner.lower()
            and r.get("state") in DECISIVE]
    mine.sort(key=lambda r: (r.get("submitted_at") or "", r.get("id") or 0))
    return bool(mine) and mine[-1]["state"] == "APPROVED" and mine[-1].get("commit_id") == head_sha


def main(argv=None) -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--owner", default="")
    ap.add_argument("--head-sha", default="")
    args = ap.parse_args(argv)
    data = json.load(sys.stdin)
    print("true" if approved(data if isinstance(data, list) else [data], args.owner, args.head_sha) else "false")
    return 0


if __name__ == "__main__":
    sys.exit(main())
