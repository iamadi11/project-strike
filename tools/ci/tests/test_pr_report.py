import json
import os
import tempfile
import unittest

import helpers
from check_pr_report import SECTIONS, check

ROOT = os.path.dirname(os.path.dirname(helpers.CI_DIR))


def filled(**override):
    body = ["Intro text", "<!-- strike-report:start -->"]
    for s in SECTIONS:
        body += [f"### {s}", override.get(s, f"Real content for {s}."), ""]
    body.append("<!-- strike-report:end -->")
    return "\n".join(body)


class PrReportTest(unittest.TestCase):
    def test_filled_report_passes(self):
        self.assertEqual(check(filled()), [])

    def test_template_as_shipped_fails(self):
        with open(os.path.join(ROOT, ".github", "PULL_REQUEST_TEMPLATE.md"), encoding="utf-8") as fh:
            problems = check(fh.read())
        self.assertEqual(len(problems), len(SECTIONS), problems)

    def test_missing_markers(self):
        self.assertTrue(check("### Summary\nstuff"))

    def test_empty_or_placeholder_section(self):
        for val in ("", "TODO", "<describe>", "- ", "<!-- fill this -->"):
            with self.subTest(val=val):
                self.assertEqual(len(check(filled(Risks=val))), 1)

    def test_none_with_reason_is_fine(self):
        self.assertEqual(check(filled(**{"Not executed": "None — all gates ran."})), [])

    def test_reads_event_and_reports_not_executed_without_body(self):
        tmp = tempfile.mkdtemp()
        event = os.path.join(tmp, "event.json")
        with open(event, "w") as fh:
            json.dump({"pull_request": {"body": filled()}}, fh)
        import subprocess
        import sys
        script = os.path.join(helpers.CI_DIR, "check_pr_report.py")
        env = {k: v for k, v in os.environ.items() if k not in ("GITHUB_EVENT_PATH", "STRIKE_PR_BODY_FILE")}
        ok = subprocess.run([sys.executable, script], env={**env, "GITHUB_EVENT_PATH": event}, capture_output=True)
        self.assertEqual(ok.returncode, 0)
        missing = subprocess.run([sys.executable, script], env=env, capture_output=True)
        self.assertEqual(missing.returncode, 78)


if __name__ == "__main__":
    unittest.main()
