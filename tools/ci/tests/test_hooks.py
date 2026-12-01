"""Tests for .claude/hooks (run against the real repo's protected-paths list)."""

import json
import os
import subprocess
import unittest

import helpers

ROOT = os.path.dirname(os.path.dirname(helpers.CI_DIR))
HOOKS = os.path.join(ROOT, ".claude", "hooks")


def run(hook, payload, governance=False):
    env = {k: v for k, v in os.environ.items() if k != "STRIKE_GOVERNANCE"}
    env["CLAUDE_PROJECT_DIR"] = ROOT
    if governance:
        env["STRIKE_GOVERNANCE"] = "1"
    return subprocess.run([os.path.join(HOOKS, hook)], input=json.dumps(payload), text=True,
                          capture_output=True, env=env, cwd=ROOT).returncode


class ProtectPathsHookTest(unittest.TestCase):
    def edit(self, path, **kw):
        return run("protect-paths.sh", {"tool_name": "Edit", "tool_input": {"file_path": path}, "cwd": ROOT}, **kw)

    def test_blocks_protected(self):
        for p in ("AGENTS.md", "tools/ci/run_gates.py", ".github/workflows/pr.yml", os.path.join(ROOT, "quality/gates.yaml"),
                  "Justfile", ".claude/hooks/guard-bash.sh", "docs/adr/0001-rust-bevy.md", "strike"):
            with self.subTest(p=p):
                self.assertEqual(self.edit(p), 2)

    def test_allows_normal_and_outside(self):
        for p in ("crates/strike-sim/src/lib.rs", "quality/baselines.json", "docs/ROADMAP.md", "/tmp/elsewhere.txt"):
            with self.subTest(p=p):
                self.assertEqual(self.edit(p), 0)

    def test_governance_mode_allows(self):
        self.assertEqual(self.edit("AGENTS.md", governance=True), 0)

    def test_notebook_path(self):
        self.assertEqual(run("protect-paths.sh", {"tool_input": {"notebook_path": "tools/ci/x.ipynb"}}), 2)


class GuardBashHookTest(unittest.TestCase):
    def bash(self, cmd, **kw):
        return run("guard-bash.sh", {"tool_name": "Bash", "tool_input": {"command": cmd}}, **kw)

    def test_blocked(self):
        for c in ("git push --force origin feat/x", "git push -f", "git push origin +feat/x",
                  "git push origin main", "git push origin HEAD:main", "git push origin feat/x:dev",
                  "git push origin refs/heads/dev", "git commit -m x --no-verify",
                  "gh api -X PUT repos/o/r/branches/dev/protection", "gh api repos/o/r/rulesets",
                  "gh repo edit --default-branch main", "gh secret set X", "gh variable set STRIKE_OWNER",
                  "echo x > AGENTS.md", "cat foo >> tools/ci/common.py", "echo x | tee quality/gates.yaml",
                  "sed -i '' s/a/b/ Justfile", "rm -rf .github", "cp /tmp/x deny.toml", "git rm docs/adr/0002-single-authoritative-simulation.md",
                  "cd . && mv x strike", "tools/setup/protect_branches.sh o/r app"):
            with self.subTest(c=c):
                self.assertEqual(self.bash(c), 2, c)

    def test_allowed(self):
        for c in ("git push -u origin feat/main-menu", "git push origin fix/dev-tools", "just test-unit",
                  "cat AGENTS.md > /tmp/copy.md", "grep -r main tools/ci", "echo hi > crates/strike-sim/notes.txt",
                  "gh pr create --base dev --title x --body y", "gh pr merge --auto --squash",
                  "sed -n 1,5p Justfile", "git diff origin/dev...HEAD"):
            with self.subTest(c=c):
                self.assertEqual(self.bash(c), 0, c)

    def test_governance_mode_allows_protected_writes_but_not_pushes(self):
        self.assertEqual(self.bash("echo x > AGENTS.md", governance=True), 0)
        self.assertEqual(self.bash("git push origin main", governance=True), 2)


if __name__ == "__main__":
    unittest.main()


class GuardBashReviewFixesTest(unittest.TestCase):
    def bash(self, cmd, cwd=ROOT):
        return run("guard-bash.sh", {"tool_name": "Bash", "tool_input": {"command": cmd}, "cwd": cwd})

    def test_payload_cwd_is_used(self):
        self.assertEqual(self.bash("echo x > workflows/pr.yml", cwd=os.path.join(ROOT, ".github")), 2)

    def test_more_writers_tags_and_releases(self):
        for c in ("sed --in-place s/a/b/ Justfile", "git -C . checkout -- AGENTS.md", "git push origin --tags",
                  "git push origin refs/tags/v1.0.0", "git push origin tag v1.0.0", "gh release create v1.0.0"):
            with self.subTest(c=c):
                self.assertEqual(self.bash(c), 2, c)
