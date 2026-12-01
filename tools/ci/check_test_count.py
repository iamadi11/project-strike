#!/usr/bin/env python3
"""Compare the real test count (from `cargo nextest list --message-format json` on stdin) with the ratcheted
minimum in quality/baselines.json. Fails if fewer tests exist than the baseline says.

    cargo nextest list ... --message-format json | python3 tools/ci/check_test_count.py --metric unit_test_count
"""

from __future__ import annotations

import argparse
import json
import sys


def count(listing: dict) -> int:
    return sum(len(s.get("testcases", {})) for s in listing.get("rust-suites", {}).values())


def main(argv=None) -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--metric", required=True, choices=["unit_test_count", "integration_test_count"])
    ap.add_argument("--baselines", default="quality/baselines.json")
    args = ap.parse_args(argv)
    raw = sys.stdin.read()
    if not raw.strip():
        print("FAIL: empty nextest listing", file=sys.stderr)
        return 1
    actual = count(json.loads(raw))
    with open(args.baselines, encoding="utf-8") as fh:
        minimum = json.load(fh)["metrics"][args.metric]["value"] or 0
    if actual < minimum:
        print(f"FAIL: {args.metric}: {actual} tests found, baseline requires >= {minimum}")
        return 1
    hint = f" (raise {args.metric} to {actual} in quality/baselines.json)" if actual > minimum else ""
    print(f"PASS: {args.metric}: {actual} >= {minimum}{hint}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
