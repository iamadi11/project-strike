import json
import unittest

import helpers
from check_ratchet import compare_metrics, compare_milestone


def m(direction, value):
    return {"direction": direction, "value": value}


GATES = "current_milestone: {m}\nmilestones: [M0, M1, M2]\ngates:\n  - id: x\n    active_from: M0\n    tiers: [pr]\n    command: \"true\"\n"


class CompareTest(unittest.TestCase):
    def test_tightening_and_unchanged_pass(self):
        old = {"size": m("max", 400), "fps": m("min", 60)}
        self.assertEqual(compare_metrics(old, {"size": m("max", 350), "fps": m("min", 61)}), [])
        self.assertEqual(compare_metrics(old, old), [])

    def test_loosening_fails(self):
        old = {"size": m("max", 400), "fps": m("min", 60)}
        self.assertEqual(len(compare_metrics(old, {"size": m("max", 401), "fps": m("min", 60)})), 1)
        self.assertEqual(len(compare_metrics(old, {"size": m("max", 400), "fps": m("min", 59.9)})), 1)

    def test_null_rules(self):
        self.assertEqual(compare_metrics({"a": m("max", None)}, {"a": m("max", 12)}), [])
        self.assertEqual(compare_metrics({"a": m("max", None)}, {"a": m("max", None)}), [])
        self.assertEqual(len(compare_metrics({"a": m("max", 12)}, {"a": m("max", None)})), 1)

    def test_removal_direction_change_and_garbage_fail(self):
        self.assertEqual(len(compare_metrics({"a": m("max", 1)}, {})), 1)
        self.assertEqual(len(compare_metrics({"a": m("max", 1)}, {"a": m("min", 1)})), 1)
        self.assertEqual(len(compare_metrics({"a": m("max", 1)}, {"a": m("max", "1")})), 1)

    def test_new_metric_needs_valid_direction(self):
        self.assertEqual(compare_metrics({}, {"b": m("min", 3)}), [])
        self.assertEqual(len(compare_metrics({}, {"b": m("up", 3)})), 1)

    def test_milestone(self):
        import yamlmini
        g = lambda x: yamlmini.loads(GATES.format(m=x))  # noqa: E731
        self.assertEqual(compare_milestone(g("M1"), g("M2")), [])
        self.assertEqual(compare_milestone(g("M1"), g("M1")), [])
        self.assertEqual(len(compare_milestone(g("M1"), g("M0"))), 1)


def baselines(**metrics):
    return json.dumps({"schema_version": 1, "metrics": metrics})


class RatchetRepoTest(helpers.GitRepoCase):
    base_files = {"quality/baselines.json": baselines(size=m("max", 400)), "quality/gates.yaml": GATES.format(m="M1")}

    def test_stricter_passes(self):
        self.write("quality/baselines.json", baselines(size=m("max", 300)))
        self.commit()
        self.assertEqual(self.run_script("check_ratchet.py").returncode, 0)

    def test_looser_fails_unless_owner_approved(self):
        self.write("quality/baselines.json", baselines(size=m("max", 500)))
        self.commit()
        self.assertEqual(self.run_script("check_ratchet.py").returncode, 1)
        self.assertEqual(self.run_script("check_ratchet.py", approved=True).returncode, 0)

    def test_milestone_regression_fails(self):
        self.write("quality/gates.yaml", GATES.format(m="M0"))
        self.commit()
        res = self.run_script("check_ratchet.py")
        self.assertEqual(res.returncode, 1)
        self.assertIn("backwards", res.stdout)


if __name__ == "__main__":
    unittest.main()


class NonFiniteTest(unittest.TestCase):
    def test_nan_and_inf_rejected(self):
        from check_ratchet import load_json
        for bad in ('{"metrics": {"a": {"direction": "max", "value": NaN}}}',
                    '{"metrics": {"a": {"direction": "min", "value": -Infinity}}}'):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                load_json(bad)

    def test_non_finite_in_dict_fails(self):
        self.assertEqual(len(compare_metrics({"a": m("max", 1)}, {"a": m("max", float("nan"))})), 1)
        self.assertEqual(len(compare_metrics({"a": m("max", float("nan"))}, {"a": m("max", 5)})), 1)


class NanRepoTest(helpers.GitRepoCase):
    base_files = {"quality/baselines.json": baselines(size=m("max", 400)), "quality/gates.yaml": GATES.format(m="M1")}

    def test_nan_in_file_fails(self):
        self.write("quality/baselines.json", '{"metrics": {"size": {"direction": "max", "value": NaN}}}')
        self.commit()
        res = self.run_script("check_ratchet.py")
        self.assertEqual(res.returncode, 1, res.stdout)
