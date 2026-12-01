#!/usr/bin/env python3
"""Run the quality gates of one tier and write a report.

    python3 tools/ci/run_gates.py --tier pr|nightly|release [--json OUT] [--gates quality/gates.yaml]
                                  [--only ID ...] [--skip ID ...] [--merge PART.json ...]

--only/--skip run a subset (e.g. the iOS gate on the self-hosted Mac); --merge combines partial reports
into the tier verdict without running anything — an active gate missing from every part is not_executed.

Gate active  <=> index(current_milestone) >= index(active_from) and tier in gate.tiers.
Status:  exit 0 -> pass | exit 78, exit 127 (command not found), missing executable, timeout -> not_executed
         | any other exit -> fail | gate not active -> inactive.
Verdict is "pass" only if every active gate passed (not_executed counts as fail).
Writes reports/gates/<tier>-<sha>.json and .md plus one log per gate. Exit 0 on pass, 1 otherwise.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import yamlmini  # noqa: E402
from common import NOT_EXECUTED, dump_json  # noqa: E402

TIERS = ("pr", "nightly", "release")
DEFAULT_TIMEOUT_S = {"pr": 1200, "nightly": 3 * 3600, "release": 4 * 3600}


def head_sha() -> str:
    explicit = os.environ.get("STRIKE_SHA") or os.environ.get("GITHUB_SHA")
    sha = explicit or subprocess.run(
        ["git", "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()
    if not sha:
        return "nogit"
    dirty = subprocess.run(["git", "status", "--porcelain"], capture_output=True, text=True).stdout.strip()
    return sha[:12] + ("-dirty" if dirty and not explicit else "")


def select(config: dict, tier: str) -> tuple[list[dict], list[dict]]:
    milestones = config["milestones"]
    current = config["current_milestone"]
    if current not in milestones:
        raise ValueError(f"current_milestone {current!r} not in milestones")
    cur = milestones.index(current)
    active, inactive = [], []
    for g in config["gates"]:
        for key in ("id", "active_from", "tiers", "command"):
            if key not in g:
                raise ValueError(f"gate {g.get('id', '?')} missing {key!r}")
        if g["active_from"] not in milestones:
            raise ValueError(f"gate {g['id']}: unknown milestone {g['active_from']!r}")
        is_active = milestones.index(g["active_from"]) <= cur and tier in g["tiers"]
        (active if is_active else inactive).append(g)
    return active, inactive


def run_gate(gate: dict, tier: str, log_path: str) -> dict:
    timeout = int(gate.get("timeout_s") or DEFAULT_TIMEOUT_S[tier])
    started = time.monotonic()
    status, code, note = "fail", None, ""
    with open(log_path, "w", encoding="utf-8") as log:
        log.write(f"$ {gate['command']}\n")
        log.flush()
        try:
            proc = subprocess.run(["bash", "-c", gate["command"]], stdout=log, stderr=subprocess.STDOUT,
                                  timeout=timeout)
            code = proc.returncode
            if code == 0:
                status = "pass"
            elif code in (NOT_EXECUTED, 127):
                status, note = "not_executed", "exit 78 (not executed)" if code == NOT_EXECUTED else "command not found"
            else:
                note = f"exit {code}"
        except subprocess.TimeoutExpired:
            status, note = "not_executed", f"timeout after {timeout}s"
        except FileNotFoundError as exc:  # bash itself missing
            status, note = "not_executed", f"missing tool: {exc}"
        log.write(f"\n[run_gates] status={status} {note}\n")
    return {"id": gate["id"], "name": gate.get("name", ""), "status": status, "exit_code": code, "note": note,
            "duration_s": round(time.monotonic() - started, 1), "log": log_path}


def merge(parts: list[dict], active: list[dict], inactive: list[dict]) -> list[dict]:
    by_id = {}
    for part in parts:
        for r in part["results"]:
            if r["status"] != "inactive":
                by_id[r["id"]] = r
    results = [by_id.get(g["id"]) or {"id": g["id"], "name": g.get("name", ""), "status": "not_executed",
                                      "note": "no result in any partial report"} for g in active]
    return results + [{"id": g["id"], "name": g.get("name", ""), "status": "inactive"} for g in inactive]


def markdown(report: dict) -> str:
    icon = {"pass": "✅", "fail": "❌", "not_executed": "⛔", "inactive": "·"}
    lines = [f"## Gates — tier `{report['tier']}` @ `{report['sha']}` (milestone {report['milestone']})", "",
             f"**Verdict: {report['verdict'].upper()}**", "", "| Gate | Status | Time | Note |", "|---|---|---|---|"]
    for r in report["results"]:
        lines.append(f"| {r['id']} | {icon[r['status']]} {r['status']} | {r.get('duration_s', '')} | {r.get('note', '')} |")
    lines += ["", "_not_executed counts as fail; inactive gates are not part of this tier/milestone._", ""]
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--tier", required=True, choices=TIERS)
    ap.add_argument("--gates", default="quality/gates.yaml")
    ap.add_argument("--json", dest="json_out", help="also write the JSON report here")
    ap.add_argument("--reports", default="reports/gates")
    ap.add_argument("--only", action="append", default=[], metavar="ID")
    ap.add_argument("--skip", action="append", default=[], metavar="ID")
    ap.add_argument("--merge", nargs="+", metavar="PART_JSON")
    args = ap.parse_args(argv)

    config = yamlmini.load_file(args.gates)
    active, inactive = select(config, args.tier)
    sha = head_sha()
    partial = bool(args.only or args.skip)

    if args.merge:
        parts = []
        for path in args.merge:
            with open(path, encoding="utf-8") as fh:
                parts.append(json.load(fh))
        results = merge(parts, active, inactive)
    else:
        known = {g["id"] for g in config["gates"]}
        for gid in args.only + args.skip:
            if gid not in known:
                raise SystemExit(f"unknown gate id {gid!r}")
        log_dir = os.path.join(args.reports, "logs", f"{args.tier}-{sha}")
        os.makedirs(log_dir, exist_ok=True)
        results = []
        for g in active:
            if (args.only and g["id"] not in args.only) or g["id"] in args.skip:
                continue
            print(f"▶ {g['id']}: {g['command']}", flush=True)
            r = run_gate(g, args.tier, os.path.join(log_dir, g["id"] + ".log"))
            print(f"  {r['status']} ({r['duration_s']}s) {r['note']}", flush=True)
            results.append(r)
        results += [{"id": g["id"], "name": g.get("name", ""), "status": "inactive"} for g in inactive]

    verdict = "pass" if all(r["status"] == "pass" for r in results if r["status"] != "inactive") else "fail"
    report = {"tier": args.tier, "sha": sha, "milestone": config["current_milestone"], "results": results,
              "verdict": verdict, "partial": partial}
    base = os.path.join(args.reports, f"{args.tier}-{sha}" + ("-partial" if partial else ""))
    dump_json(report, base + ".json")
    if args.json_out:
        dump_json(report, args.json_out)
    md = markdown(report)
    with open(base + ".md", "w", encoding="utf-8") as fh:
        fh.write(md)
    if os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as fh:
            fh.write(md)
    print(md)
    print(f"report: {base}.json")
    return 0 if verdict == "pass" else 1


if __name__ == "__main__":
    sys.exit(main())
