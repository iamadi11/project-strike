import os
import unittest

import helpers  # noqa: F401  (sets sys.path)
import yamlmini

ROOT = os.path.dirname(os.path.dirname(helpers.CI_DIR))


class YamlMiniTest(unittest.TestCase):
    def test_parses_real_gates_file(self):
        d = yamlmini.load_file(os.path.join(ROOT, "quality", "gates.yaml"))
        self.assertEqual(d["schema_version"], 1)
        self.assertIn(d["current_milestone"], d["milestones"])
        ids = [g["id"] for g in d["gates"]]
        self.assertEqual(len(ids), len(set(ids)))
        for g in d["gates"]:
            self.assertIsInstance(g["tiers"], list)
            self.assertIsInstance(g["command"], str)

    def test_scalars_lists_and_comments(self):
        d = yamlmini.loads("""
a: 1          # comment
b: "x # not a comment"
c: [M0, 'M1', 3]
d: true
e: null
f: 2.5
items:
  - id: one
    tiers: [pr]
  - id: two
    note: plain text, with comma
plain:
  - x
  - y
""")
        self.assertEqual(d["a"], 1)
        self.assertEqual(d["b"], "x # not a comment")
        self.assertEqual(d["c"], ["M0", "M1", 3])
        self.assertIs(d["d"], True)
        self.assertIsNone(d["e"])
        self.assertEqual(d["f"], 2.5)
        self.assertEqual(d["items"], [{"id": "one", "tiers": ["pr"]}, {"id": "two", "note": "plain text, with comma"}])
        self.assertEqual(d["plain"], ["x", "y"])

    def test_rejects_unsupported(self):
        for bad in ("a: &anchor 1", "a: {x: 1}", "a:\n\tb: 1", "a: 1\n  b: 2", "just text"):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                yamlmini.loads(bad)


if __name__ == "__main__":
    unittest.main()
