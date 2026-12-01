"""Test helpers: throwaway git repos and script runners (stdlib only)."""

from __future__ import annotations

import os
import subprocess
import sys
import tempfile
import unittest

CI_DIR = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, CI_DIR)


class GitRepoCase(unittest.TestCase):
    """Each test gets a repo with branch `dev` (base) and a working branch `feat/x`."""

    base_files: dict[str, str] = {}

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.repo = self._tmp.name
        self.git("init", "-q", "-b", "dev")
        self.git("config", "user.email", "ci@example.invalid")
        self.git("config", "user.name", "ci")
        self.git("config", "commit.gpgsign", "false")
        for path, text in self.base_files.items():
            self.write(path, text)
        self.commit("base")
        self.git("switch", "-q", "-c", "feat/x")

    def tearDown(self):
        self._tmp.cleanup()

    def git(self, *args):
        return subprocess.run(["git", *args], cwd=self.repo, check=True, capture_output=True, text=True).stdout

    def write(self, path, text):
        full = os.path.join(self.repo, path)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "w", encoding="utf-8") as fh:
            fh.write(text)

    def delete(self, path):
        os.remove(os.path.join(self.repo, path))

    def commit(self, msg="change"):
        self.git("add", "-A")
        self.git("commit", "-q", "--allow-empty", "-m", msg)

    def run_script(self, name, *args, approved=False, env_extra=None):
        env = {k: v for k, v in os.environ.items()
               if k not in ("STRIKE_OWNER_APPROVED", "GITHUB_BASE_REF", "GITHUB_EVENT_PATH", "STRIKE_PR_BODY_FILE")}
        env["STRIKE_BASE_REF"] = "dev"
        if approved:
            env["STRIKE_OWNER_APPROVED"] = "true"
        env.update(env_extra or {})
        return subprocess.run([sys.executable, os.path.join(CI_DIR, name), *args], cwd=self.repo, env=env,
                              capture_output=True, text=True)
