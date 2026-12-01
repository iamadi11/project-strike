#!/usr/bin/env python3
"""G0.baseline-ratchet: quality/baselines.json and current_milestone may only get stricter.

Rules vs base: a `max` metric may only decrease, a `min` metric only increase; null -> value is allowed
(first measurement); value -> null, removing a metric, or changing its direction is loosening;
current_milestone (quality/gates.yaml) may not move backwards. Violations fail unless owner-approved.
"""

from __future__ import annotations

import argparse
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import yamlmini  # noqa: E402
from common import base_ref, finish, merge_base, no_base, read_at  # noqa: E402

BASELINES = "quality/baselines.json"
GATES = "quality/gates.yaml"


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
        if ov is None:
            continue  # first measurement may set any value
        if nv is None:
            out.append(f"metric '{name}' reset {ov} -> null")
        elif not isinstance(nv, (int, float)) or isinstance(nv, bool):
            out.append(f"metric '{name}' value is not a number: {nv!r}")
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
    args = ap.parse_args(argv)
    what = "baseline ratchet"
    base = base_ref(args.base)
    if not base:
        return no_base(what)
    mb = merge_base(base)
    violations = []
    with open(BASELINES, encoding="utf-8") as fh:
        new_b = json.load(fh)
    old_text = read_at(mb, BASELINES)
    if old_text is not None:
        violations += compare_metrics(json.loads(old_text).get("metrics", {}), new_b.get("metrics", {}))
    else:
        print(f"note: {BASELINES} absent at base — nothing to ratchet against")
    old_g = read_at(mb, GATES)
    if old_g is not None:
        violations += compare_milestone(yamlmini.loads(old_g), yamlmini.load_file(GATES))
    print(f"base={base} ({mb[:12]})")
    return finish(violations, what)


if __name__ == "__main__":
    sys.exit(main())
