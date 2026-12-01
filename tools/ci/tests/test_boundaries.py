import unittest

import helpers  # noqa: F401
from check_boundaries import INTERNAL, violations


def meta(deps: dict[str, list]):
    """deps: crate -> list of dep names or (name, kind) tuples. All keys are workspace members."""
    pkgs = []
    for name, ds in deps.items():
        dl = [{"name": d, "kind": None} if isinstance(d, str) else {"name": d[0], "kind": d[1]} for d in ds]
        pkgs.append({"id": name, "name": name, "dependencies": dl})
    return {"packages": pkgs, "workspace_members": list(deps)}


GOOD = {
    "strike-sim": [("proptest", "dev")],
    "strike-proto": [],
    "strike-data": [],
    "strike-net": ["strike-proto", "lightyear"],
    "strike-game": ["strike-sim", "strike-data", "strike-net", "bevy", "avian3d"],
    "strike-client": ["strike-game", "bevy"],
    "strike-server": ["strike-game"],
    "strike-desktop": ["strike-client", "bevy"],
    "strike-mobile": ["strike-client", "bevy"],
}


class BoundariesTest(unittest.TestCase):
    def test_current_layout_passes(self):
        self.assertEqual(violations(meta(GOOD)), [])

    def check_bad(self, crate, dep, expect):
        layout = {k: list(v) for k, v in GOOD.items()}
        layout.setdefault(crate, []).append(dep)
        found = violations(meta(layout))
        self.assertTrue(any(expect in v for v in found), found)

    def test_sim_must_stay_engine_free(self):
        self.check_bad("strike-sim", "bevy", "pure crate")
        self.check_bad("strike-sim", "tokio", "pure crate")
        self.check_bad("strike-sim", ("bevy", "dev"), "forbidden")
        self.check_bad("strike-sim", "strike-proto", "internal dependency not allowed")

    def test_sockets_only_in_net(self):
        self.check_bad("strike-game", "lightyear", "only strike-net")
        self.check_bad("strike-client", "mdns-sd", "only strike-net")

    def test_nothing_depends_on_client_or_apps(self):
        self.check_bad("strike-game", "strike-client", "nothing may depend")
        self.check_bad("strike-client", "strike-server", "nothing may depend")

    def test_unknown_crate_needs_rule(self):
        layout = dict(GOOD, **{"strike-new": []})
        self.assertTrue(any("no boundary rule" in v for v in violations(meta(layout))))

    def test_every_rule_target_is_known(self):
        for crate, allowed in INTERNAL.items():
            self.assertTrue(allowed <= set(INTERNAL), crate)


if __name__ == "__main__":
    unittest.main()
