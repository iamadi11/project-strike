import unittest

import helpers
from common import glob_to_regex

PROTECTED = "# comment\nAGENTS.md\n.github/**\ntools/ci/**\nquality/protected-paths.txt\nstrike\n"


class GlobTest(unittest.TestCase):
    def test_glob_semantics(self):
        self.assertTrue(glob_to_regex(".github/**").match(".github/workflows/pr.yml"))
        self.assertTrue(glob_to_regex("docs/adr/**").match("docs/adr/0001-x.md"))
        self.assertFalse(glob_to_regex("docs/adr/**").match("docs/adrx/1.md"))
        self.assertTrue(glob_to_regex("*.md").match("README.md"))
        self.assertFalse(glob_to_regex("*.md").match("docs/README.md"))
        self.assertTrue(glob_to_regex("**/Cargo.toml").match("Cargo.toml"))
        self.assertTrue(glob_to_regex("**/Cargo.toml").match("crates/a/Cargo.toml"))
        self.assertFalse(glob_to_regex("strike").match("strike-sim/x"))


class ProtectedPathsTest(helpers.GitRepoCase):
    base_files = {"quality/protected-paths.txt": PROTECTED, "AGENTS.md": "rules\n", "src/lib.rs": "",
                  ".github/workflows/pr.yml": "on: pull_request\n"}

    def test_unprotected_change_passes(self):
        self.write("src/lib.rs", "pub fn x() {}\n")
        self.commit()
        self.assertEqual(self.run_script("check_protected_paths.py").returncode, 0)

    def test_protected_change_fails(self):
        self.write(".github/workflows/pr.yml", "on: push\n")
        self.commit()
        res = self.run_script("check_protected_paths.py")
        self.assertEqual(res.returncode, 1, res.stdout)
        self.assertIn(".github/workflows/pr.yml", res.stdout)

    def test_uncommitted_and_untracked_changes_count(self):
        self.write("AGENTS.md", "weaker rules\n")
        self.assertEqual(self.run_script("check_protected_paths.py").returncode, 1)
        self.git("checkout", "AGENTS.md")
        self.write("tools/ci/new_check.py", "")
        self.assertEqual(self.run_script("check_protected_paths.py").returncode, 1)

    def test_owner_approval_allows(self):
        self.write("AGENTS.md", "new rules\n")
        self.commit()
        res = self.run_script("check_protected_paths.py", approved=True)
        self.assertEqual(res.returncode, 0, res.stdout)
        self.assertIn("owner approved", res.stdout)

    def test_unprotecting_via_list_edit_still_fails(self):
        self.write("quality/protected-paths.txt", "# nothing protected\n")
        self.write("AGENTS.md", "anything goes\n")
        self.commit()
        res = self.run_script("check_protected_paths.py")
        self.assertEqual(res.returncode, 1)
        self.assertIn("AGENTS.md", res.stdout)

    def test_missing_base_is_not_executed(self):
        res = self.run_script("check_protected_paths.py", env_extra={"STRIKE_BASE_REF": "nope"})
        # falls back to `dev`, which exists here
        self.assertEqual(res.returncode, 0)
        self.git("branch", "-m", "dev", "olddev")
        res = self.run_script("check_protected_paths.py", env_extra={"STRIKE_BASE_REF": "nope"})
        self.assertEqual(res.returncode, 78)


if __name__ == "__main__":
    unittest.main()


class QuotedPathsTest(helpers.GitRepoCase):
    """Reviewer finding: git quotes non-ASCII paths unless core.quotePath=false; spaces broke .split()."""
    base_files = {"quality/protected-paths.txt": PROTECTED, "README.md": "x\n"}

    def test_non_ascii_protected_path_is_caught(self):
        self.write(".github/workflows/ü.yml", "on: push\n")
        self.commit()
        res = self.run_script("check_protected_paths.py")
        self.assertEqual(res.returncode, 1, res.stdout)
        self.assertIn("ü.yml", res.stdout)

    def test_space_in_protected_path_is_caught(self):
        self.write("tools/ci/my check.py", "")
        self.commit()
        self.assertEqual(self.run_script("check_protected_paths.py").returncode, 1)


class HeadModeTest(helpers.GitRepoCase):
    """--head judges a commit as data (CI governance job), ignoring the working tree."""
    base_files = {"quality/protected-paths.txt": PROTECTED, "AGENTS.md": "rules\n"}

    def test_head_commit_is_judged_not_worktree(self):
        self.write("AGENTS.md", "changed\n")
        self.commit()
        head = self.git("rev-parse", "HEAD").strip()
        self.git("switch", "-q", "dev")  # worktree now clean = base
        self.assertEqual(self.run_script("check_protected_paths.py").returncode, 0)
        self.assertEqual(self.run_script("check_protected_paths.py", "--head", head).returncode, 1)
