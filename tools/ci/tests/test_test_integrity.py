import unittest

import helpers
from check_test_integrity import compare, scan

LIB = """
pub fn add(a: i32, b: i32) -> i32 { a + b }

#[cfg(test)]
mod tests {
    use super::*;
    // #[test] in a comment does not count
    #[test]
    fn adds() { assert_eq!(add(1, 2), 3); }

    #[tokio::test(flavor = "multi_thread")]
    async fn async_adds() {}

    proptest::proptest! {
        #[test]
        fn commutes(a in 0i32..10, b in 0i32..10) { assert_eq!(add(a, b), add(b, a)); }
    }
}
"""


class ScanTest(unittest.TestCase):
    def test_counts(self):
        s = scan({"lib.rs": LIB})
        self.assertEqual(s["tests"], 3)
        self.assertEqual(s["cfg_test"], 1)
        self.assertEqual(s["ignore"], 0)

    def test_detects_disabling_tricks(self):
        base = scan({"lib.rs": LIB})
        for trick in ["#[ignore]\n#[test]\nfn x() {}", "#[cfg(any())]\n#[test]\nfn x() {}",
                      "#[cfg(FALSE)]\nmod t {}", "#[cfg(not(all()))]\nmod t {}",
                      "#[test]\nfn x() {\n    return;\n    assert!(false);\n}"]:
            with self.subTest(trick=trick):
                self.assertTrue(compare(base, scan({"lib.rs": LIB + trick})), trick)


class IntegrityRepoTest(helpers.GitRepoCase):
    base_files = {"src/lib.rs": LIB, "tests/it.rs": "#[test]\nfn it() {}\n", ".config/nextest.toml": "[profile.default]\n"}

    def check(self, **kw):
        return self.run_script("check_test_integrity.py", **kw)

    def test_adding_tests_passes(self):
        self.write("src/more.rs", "#[cfg(test)]\nmod t {\n#[test]\nfn more() {}\n}\n")
        self.commit()
        self.assertEqual(self.check().returncode, 0)

    def test_removing_a_test_fails(self):
        self.write("src/lib.rs", LIB.replace("#[tokio::test(flavor = \"multi_thread\")]\n    async fn async_adds() {}", ""))
        self.commit()
        res = self.check()
        self.assertEqual(res.returncode, 1, res.stdout)
        self.assertIn("test count dropped", res.stdout)

    def test_ignore_fails_unless_owner_approved(self):
        self.write("src/lib.rs", LIB.replace("    #[test]\n    fn adds", "    #[ignore]\n    #[test]\n    fn adds"))
        self.commit()
        self.assertEqual(self.check().returncode, 1)
        self.assertEqual(self.check(approved=True).returncode, 0)

    def test_deleting_tests_dir_file_fails(self):
        self.delete("tests/it.rs")
        self.write("src/extra.rs", "#[test]\nfn replacement() {}\n")  # keeps the count equal
        self.commit()
        res = self.check()
        self.assertEqual(res.returncode, 1)
        self.assertIn("deleted test file: tests/it.rs", res.stdout)

    def test_removing_cfg_test_module_fails(self):
        self.write("src/lib.rs", "pub fn add() {}\n#[test]\nfn adds() {}\n#[test]\nfn b() {}\n#[test]\nfn c() {}\n")
        self.commit()
        res = self.check()
        self.assertEqual(res.returncode, 1)
        self.assertIn("cfg(test)", res.stdout)

    def test_nextest_config_change_fails(self):
        self.write(".config/nextest.toml", "[profile.default]\ndefault-filter = 'not test(slow)'\n")
        self.commit()
        res = self.check()
        self.assertEqual(res.returncode, 1)
        self.assertIn("nextest.toml", res.stdout)


if __name__ == "__main__":
    unittest.main()


class StrongerChecksTest(unittest.TestCase):
    """Reviewer findings: cfg_attr ignore, more disabling cfgs, rename/swap of tests, suppressions."""

    def test_more_disabling_tricks(self):
        base = scan({"lib.rs": LIB})
        for trick in ['#[cfg_attr(all(), ignore)]\n#[test]\nfn x() {}', '#[cfg(not(test))]\nmod t {}',
                      '#[cfg(miri)]\nmod t {}', '#[cfg(feature = "never")]\nmod t {}',
                      '#[allow(clippy::all)]\nfn y() {}', '#![allow(warnings)]', '#[expect(dead_code)]\nfn z() {}']:
            with self.subTest(trick=trick):
                self.assertTrue(compare(base, scan({"lib.rs": LIB + trick})), trick)

    def test_swapping_a_real_test_for_a_trivial_one_fails(self):
        swapped = LIB.replace("fn adds()", "fn trivially_true()")
        problems = compare(scan({"lib.rs": LIB}), scan({"lib.rs": swapped}))
        self.assertTrue(any("adds" in p for p in problems), problems)

    def test_moving_a_test_between_files_passes(self):
        moved_out = LIB.replace("    #[test]\n    fn adds() { assert_eq!(add(1, 2), 3); }\n", "")
        new = {"lib.rs": moved_out, "other.rs": "#[test]\nfn adds() {}\n"}
        self.assertEqual(compare(scan({"lib.rs": LIB}), scan(new)), [])


class LintTableRepoTest(helpers.GitRepoCase):
    base_files = {"Cargo.toml": "[workspace]\n\n[workspace.lints.rust]\nunsafe_code = \"forbid\"\n",
                  "a/Cargo.toml": "[package]\nname = \"a\"\n\n[lints]\nworkspace = true\n"}

    def test_weakening_workspace_lints_fails(self):
        self.write("Cargo.toml", "[workspace]\n\n[workspace.lints.rust]\nunsafe_code = \"allow\"\n")
        self.commit()
        res = self.run_script("check_test_integrity.py")
        self.assertEqual(res.returncode, 1, res.stdout)
        self.assertIn("lint table changed in Cargo.toml", res.stdout)

    def test_new_crate_must_inherit_workspace_lints(self):
        self.write("b/Cargo.toml", "[package]\nname = \"b\"\n\n[lints]\nworkspace = true\n")
        self.commit()
        self.assertEqual(self.run_script("check_test_integrity.py").returncode, 0)
        self.write("c/Cargo.toml", "[package]\nname = \"c\"\n\n[lints.clippy]\nall = \"allow\"\n")
        self.commit()
        self.assertEqual(self.run_script("check_test_integrity.py").returncode, 1)
