import unittest

import helpers  # noqa: F401
from owner_approval import approved

HEAD = "a" * 40


def r(login, state, sha=HEAD, at="2026-12-01T10:00:00Z", rid=1):
    return {"id": rid, "user": {"login": login}, "state": state, "commit_id": sha, "submitted_at": at}


class OwnerApprovalTest(unittest.TestCase):
    def test_owner_approval_on_head(self):
        self.assertTrue(approved([r("Boss", "APPROVED")], "boss", HEAD))

    def test_other_users_do_not_count(self):
        self.assertFalse(approved([r("someone", "APPROVED")], "boss", HEAD))

    def test_stale_approval_does_not_count(self):
        self.assertFalse(approved([r("boss", "APPROVED", sha="b" * 40)], "boss", HEAD))

    def test_latest_decisive_review_wins_and_comments_are_ignored(self):
        reviews = [r("boss", "APPROVED", at="2026-12-01T10:00:00Z", rid=1),
                   r("boss", "CHANGES_REQUESTED", at="2026-12-01T11:00:00Z", rid=2),
                   r("boss", "COMMENTED", at="2026-12-01T12:00:00Z", rid=3)]
        self.assertFalse(approved(reviews, "boss", HEAD))
        reviews.append(r("boss", "APPROVED", at="2026-12-01T13:00:00Z", rid=4))
        self.assertTrue(approved(reviews, "boss", HEAD))

    def test_dismissed_and_paginated_input(self):
        pages = [[r("boss", "APPROVED", rid=1)], [r("boss", "DISMISSED", at="2026-12-02T00:00:00Z", rid=2)]]
        self.assertFalse(approved(pages, "boss", HEAD))

    def test_fail_closed_without_owner(self):
        self.assertFalse(approved([r("boss", "APPROVED")], "", HEAD))


if __name__ == "__main__":
    unittest.main()
