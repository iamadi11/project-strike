#!/usr/bin/env python3
"""G1.boundaries: enforce the crate dependency rules of docs/ARCHITECTURE.md §3 from `cargo metadata`.

Rules (normal + build dependencies; dev-dependencies only checked against FORBIDDEN_PURE for pure crates):
  * every workspace member must have a rule (new crate => add a rule here, which is a governance change);
  * internal (workspace) dependencies must be in the member's allow-list;
  * pure crates (strike-sim, strike-proto, strike-data) may use only their listed external crates —
    never bevy*, lightyear*, avian*, IO/async/network crates;
  * only strike-net may depend on lightyear*/mdns-sd (gameplay never touches sockets);
  * nothing inside crates/ depends on strike-client or an app.
Leaf crates the architecture doesn't detail (input, device, render, content, progress, diag) may depend on
the pure crates only. ponytail: direct dependencies are checked; transitive edges follow from the allow-lists.
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import NOT_EXECUTED  # noqa: E402

PURE = {"strike-sim", "strike-proto", "strike-data"}
LEAF_INTERNAL = PURE
INTERNAL = {
    "strike-sim": set(),
    "strike-proto": {"strike-sim"},
    "strike-data": {"strike-sim"},
    "strike-net": {"strike-proto", "strike-sim"},
    "strike-game": {"strike-sim", "strike-data", "strike-net"},
    "strike-client": {"strike-game", "strike-input", "strike-render", "strike-device", "strike-content",
                      "strike-progress", "strike-diag"},
    "strike-lab": {"strike-game", "strike-net", "strike-sim"},
    "strike-input": LEAF_INTERNAL, "strike-device": LEAF_INTERNAL, "strike-render": LEAF_INTERNAL,
    "strike-content": LEAF_INTERNAL, "strike-progress": LEAF_INTERNAL, "strike-diag": LEAF_INTERNAL,
    "strike-server": {"strike-game", "strike-diag"},
    "strike-desktop": {"strike-client"},
    "strike-mobile": {"strike-client"},
}
EXTERNAL_ALLOW = {
    "strike-sim": {"glam", "serde", "rand_chacha"},
    "strike-proto": {"serde", "bitcode"},
    "strike-data": {"serde", "ron"},
}
FORBIDDEN_PURE = re.compile(r"^(bevy.*|lightyear.*|avian.*|tokio.*|async-.*|mdns-sd|reqwest|hyper.*|socket2|mio)$")
NET_ONLY = re.compile(r"^(lightyear.*|mdns-sd|tokio.*|mio|socket2|quinn.*|async-net|async-io|smol|reqwest|hyper.*|ureq|tungstenite.*|renet.*|bevy_replicon.*|naia.*|laminar|webrtc.*|wtransport)$")
APPS = {"strike-server", "strike-desktop", "strike-mobile"}


def violations(metadata: dict) -> list[str]:
    members = {p["id"] for p in metadata["packages"] if p["id"] in set(metadata["workspace_members"])}
    pkgs = [p for p in metadata["packages"] if p["id"] in members]
    names = {p["name"] for p in pkgs}
    out = []
    for p in pkgs:
        name = p["name"]
        if name not in INTERNAL:
            out.append(f"{name}: no boundary rule (add it to tools/ci/check_boundaries.py)")
            continue
        for d in p["dependencies"]:
            dep, kind = d["name"], d.get("kind") or "normal"
            if kind == "dev":
                if name in PURE and FORBIDDEN_PURE.match(dep):
                    out.append(f"{name}: dev-dependency on forbidden crate '{dep}'")
                continue
            if dep in names:
                if dep not in INTERNAL[name]:
                    out.append(f"{name} -> {dep}: internal dependency not allowed")
                if dep in APPS or (dep == "strike-client" and name not in APPS):
                    out.append(f"{name} -> {dep}: nothing may depend on apps or strike-client")
                continue
            if name in PURE and (FORBIDDEN_PURE.match(dep) or dep not in EXTERNAL_ALLOW[name]):
                out.append(f"{name} -> {dep}: pure crate may only use {sorted(EXTERNAL_ALLOW[name])}")
            elif NET_ONLY.match(dep) and name != "strike-net":
                out.append(f"{name} -> {dep}: only strike-net may use networking crates")
    return out


def main(argv=None) -> int:
    try:
        res = subprocess.run(["cargo", "metadata", "--format-version", "1", "--no-deps"],
                             capture_output=True, text=True)
    except FileNotFoundError:
        print("NOT EXECUTED: cargo not found", file=sys.stderr)
        return NOT_EXECUTED
    if res.returncode != 0:
        print(res.stderr, file=sys.stderr)
        return 1
    found = violations(json.loads(res.stdout))
    for v in found:
        print(f"  - {v}")
    print("PASS: crate boundaries" if not found else f"FAIL: crate boundaries — {len(found)} violation(s)")
    return 0 if not found else 1


if __name__ == "__main__":
    sys.exit(main())
