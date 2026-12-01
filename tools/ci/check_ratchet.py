#!/usr/bin/env python3
"""G0.baseline-ratchet: quality/baselines.json and current_milestone may only get stricter.

Rules vs base: a `max` metric may only decrease, a `min` metric only increase; null -> value is allowed
(first measurement); value -> null, removing a metric, or changing its direction is loosening;
current_milestone (quality/gates.yaml) may not move backwards. Violations fail unless owner-approved.
"""

from __future__ import annotations

import argparse
import json
import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import yamlmini  # noqa: E402
from common import base_ref, finish, head_ref, merge_base, no_base, read_at, read_head  # noqa: E402

BASELINES = "quality/baselines.json"
GATES = "quality/gates.yaml"


def _reject_constant(name):
    raise ValueError(f"non-finite number {name} is not allowed in baselines")


def load_json(text: str) -> dict:
    """json.loads that rejects NaN/Infinity (they would make every comparison false and freeze the ratchet)."""
    return json.loads(text, parse_constant=_reject_constant)


def _num(v) -> bool:
    return isinstance(v, (int, float)) and not isinstance(v, bool) and math.isfinite(v)


def compare_metrics(old: dict, new: dict) -> list[str]:
    out = []
    for name, o in old.items():
        n = new.get(name)
        if n is None:
            out.append(f"metric '{name}' removed")
            continue
        if n.get("direction") != o.get("direction"):
            out.append(f"metric '{name}' direction changed {o.get('direction')} -> {n.get('direction')}")
            continue
        ov, nv = o.get("value"), n.get("value")
        if nv is not None and not _num(nv):
            out.append(f"metric '{name}' value is not a finite number: {nv!r}")
            continue
        if ov is None:
            continue  # first measurement may set any value
        if not _num(ov):
            out.append(f"metric '{name}' base value is not a finite number: {ov!r}")
        elif nv is None:
            out.append(f"metric '{name}' reset {ov} -> null")
        elif o["direction"] == "max" and nv > ov:
            out.append(f"metric '{name}' (max) loosened {ov} -> {nv}")
        elif o["direction"] == "min" and nv < ov:
            out.append(f"metric '{name}' (min) loosened {ov} -> {nv}")
    for name, n in new.items():
        if name not in old and n.get("direction") not in ("max", "min"):
            out.append(f"new metric '{name}' has invalid direction {n.get('direction')!r}")
    return out


def compare_milestone(old_gates: dict, new_gates: dict) -> list[str]:
    ms = new_gates["milestones"]
    old_m, new_m = old_gates["current_milestone"], new_gates["current_milestone"]
    if new_m not in ms:
        return [f"current_milestone {new_m!r} not in milestones"]
    if old_m in ms and ms.index(new_m) < ms.index(old_m):
        return [f"current_milestone moved backwards {old_m} -> {new_m}"]
    return []


def main(argv=None) -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--base")
    ap.add_argument("--head", help="judge this commit instead of the working tree")
    args = ap.parse_args(argv)
    what = "baseline ratchet"
    base = base_ref(args.base)
    if not base:
        return no_base(what)
    head = head_ref(args.head)
    mb = merge_base(base, head)
    violations = []
    new_text = read_head(BASELINES, head)
    if new_text is None:
        return finish([f"{BASELINES} missing"], what)
    try:
        new_b = load_json(new_text)
        old_text = read_at(mb, BASELINES)
        old_b = load_json(old_text) if old_text is not None else None
    except ValueError as exc:
        return finish([str(exc)], what)
    if old_b is not None:
        violations += compare_metrics(old_b.get("metrics", {}), new_b.get("metrics", {}))
    else:
        print(f"note: {BASELINES} absent at base — nothing to ratchet against")
    old_g, new_g = read_at(mb, GATES), read_head(GATES, head)
    if old_g is not None and new_g is not None:
        violations += compare_milestone(yamlmini.loads(old_g), yamlmini.loads(new_g))
    print(f"base={base} ({mb[:12]})")
    return finish(violations, what)


if __name__ == "__main__":
    sys.exit(main())
