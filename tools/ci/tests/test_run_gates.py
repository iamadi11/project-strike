import json
import os
import subprocess
import sys
import tempfile
import unittest

import helpers
import run_gates
import yamlmini

GATES = """
schema_version: 1
current_milestone: M1
milestones: [M0, M1, M2]
gates:
  - id: A.pass
    active_from: M0
    tiers: [pr]
    command: "true"
  - id: B.fail
    active_from: M1
    tiers: [pr, nightly]
    command: "exit 3"
  - id: C.not-executed
    active_from: M0
    tiers: [pr]
    command: "exit 78"
  - id: D.missing-tool
    active_from: M0
    tiers: [pr]
    command: definitely-not-a-real-tool-xyz
  - id: E.timeout
    active_from: M0
    tiers: [pr]
    timeout_s: 1
    command: sleep 5
  - id: F.future
    active_from: M2
    tiers: [pr]
    command: "exit 1"
  - id: G.other-tier
    active_from: M0
    tiers: [release]
    command: "exit 1"
"""


class SelectTest(unittest.TestCase):
    def test_activation_by_milestone_and_tier(self):
        cfg = yamlmini.loads(GATES)
        active, inactive = run_gates.select(cfg, "pr")
        self.assertEqual([g["id"] for g in active], ["A.pass", "B.fail", "C.not-executed", "D.missing-tool", "E.timeout"])
        self.assertEqual({g["id"] for g in inactive}, {"F.future", "G.other-tier"})
        active, _ = run_gates.select(cfg, "nightly")
        self.assertEqual([g["id"] for g in active], ["B.fail"])

    def test_unknown_milestone_fails_closed(self):
        cfg = yamlmini.loads(GATES.replace("current_milestone: M1", "current_milestone: M9"))
        with self.assertRaises(ValueError):
            run_gates.select(cfg, "pr")


class RunTest(unittest.TestCase):
    def run_tier(self, gates_text, tier="pr"):
        tmp = tempfile.mkdtemp()
        path = os.path.join(tmp, "gates.yaml")
        with open(path, "w") as fh:
            fh.write(gates_text)
        out = os.path.join(tmp, "out.json")
        proc = subprocess.run([sys.executable, os.path.join(helpers.CI_DIR, "run_gates.py"), "--tier", tier,
                               "--gates", path, "--reports", os.path.join(tmp, "reports"), "--json", out],
                              cwd=tmp, capture_output=True, text=True, env={**os.environ, "GITHUB_SHA": "abc123def4567", "STRIKE_SHA": "abc123def4567"})
        with open(out) as fh:
            return proc, json.load(fh), tmp

    def test_status_mapping_and_verdict(self):
        proc, report, tmp = self.run_tier(GATES)
        status = {r["id"]: r["status"] for r in report["results"]}
        self.assertEqual(status, {"A.pass": "pass", "B.fail": "fail", "C.not-executed": "not_executed",
                                  "D.missing-tool": "not_executed", "E.timeout": "not_executed",
                                  "F.future": "inactive", "G.other-tier": "inactive"})
        self.assertEqual(report["verdict"], "fail")
        self.assertEqual(proc.returncode, 1)
        self.assertTrue(os.path.exists(os.path.join(tmp, "reports", "pr-abc123def456.json")))
        self.assertTrue(os.path.exists(os.path.join(tmp, "reports", "pr-abc123def456.md")))

    def test_not_executed_alone_fails_verdict(self):
        only = GATES.split("  - id: B.fail")[0] + "  - id: C\n    active_from: M0\n    tiers: [pr]\n    command: \"exit 78\"\n"
        proc, report, _ = self.run_tier(only)
        self.assertEqual(report["verdict"], "fail")
        self.assertEqual(proc.returncode, 1)

    def test_all_pass(self):
        only = GATES.split("  - id: B.fail")[0]
        proc, report, _ = self.run_tier(only)
        self.assertEqual(report["verdict"], "pass")
        self.assertEqual(proc.returncode, 0)


if __name__ == "__main__":
    unittest.main()


class SubsetAndMergeTest(unittest.TestCase):
    GATES2 = """
current_milestone: M0
milestones: [M0]
gates:
  - id: linux
    active_from: M0
    tiers: [nightly]
    command: "true"
  - id: ios
    active_from: M0
    tiers: [nightly]
    command: "true"
"""

    def gates(self, *args, tmp):
        path = os.path.join(tmp, "gates.yaml")
        with open(path, "w") as fh:
            fh.write(SubsetAndMergeTest.GATES2)
        return subprocess.run([sys.executable, os.path.join(helpers.CI_DIR, "run_gates.py"), "--tier", "nightly",
                               "--gates", path, "--reports", os.path.join(tmp, "r"), *args],
                              cwd=tmp, capture_output=True, text=True, env={**os.environ, "GITHUB_SHA": "f" * 40, "STRIKE_SHA": "f" * 40})

    def test_missing_part_is_not_executed_and_full_merge_passes(self):
        tmp = tempfile.mkdtemp()
        a = os.path.join(tmp, "a.json")
        b = os.path.join(tmp, "b.json")
        self.assertEqual(self.gates("--skip", "ios", "--json", a, tmp=tmp).returncode, 0)
        with open(a) as fh:
            part = json.load(fh)
        self.assertTrue(part["partial"])
        self.assertNotIn("ios", [r["id"] for r in part["results"]])
        out = os.path.join(tmp, "m.json")
        res = self.gates("--merge", a, "--json", out, tmp=tmp)
        self.assertEqual(res.returncode, 1)
        with open(out) as fh:
            self.assertEqual({r["id"]: r["status"] for r in json.load(fh)["results"]}["ios"], "not_executed")
        self.assertEqual(self.gates("--only", "ios", "--json", b, tmp=tmp).returncode, 0)
        self.assertEqual(self.gates("--merge", a, b, "--json", out, tmp=tmp).returncode, 0)

    def test_unknown_gate_id_rejected(self):
        tmp = tempfile.mkdtemp()
        self.assertNotEqual(self.gates("--only", "nope", tmp=tmp).returncode, 0)
