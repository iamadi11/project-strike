import json
import os
import subprocess
import sys
import tempfile
import unittest

import helpers
from check_test_count import count

LISTING = {"rust-suites": {"a": {"testcases": {"t1": {}, "t2": {}}}, "b": {"testcases": {"t3": {}}}}}


class TestCountTest(unittest.TestCase):
    def run_check(self, listing, minimum):
        tmp = tempfile.mkdtemp()
        path = os.path.join(tmp, "b.json")
        with open(path, "w") as fh:
            json.dump({"metrics": {"unit_test_count": {"direction": "min", "value": minimum}}}, fh)
        return subprocess.run([sys.executable, os.path.join(helpers.CI_DIR, "check_test_count.py"), "--metric",
                               "unit_test_count", "--baselines", path], input=json.dumps(listing), text=True,
                              capture_output=True).returncode

    def test_count(self):
        self.assertEqual(count(LISTING), 3)

    def test_below_baseline_fails_and_at_or_above_passes(self):
        self.assertEqual(self.run_check(LISTING, 4), 1)
        self.assertEqual(self.run_check(LISTING, 3), 0)
        self.assertEqual(self.run_check(LISTING, 0), 0)


if __name__ == "__main__":
    unittest.main()
