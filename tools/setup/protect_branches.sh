#!/usr/bin/env bash
# OWNER RUNS THIS — Claude must never run it (AGENTS.md §10). Configures branch protection per SETUP.md §4.
#   tools/setup/protect_branches.sh <owner>/<repo> <release-app-id>
# <release-app-id> is the numeric "App ID" from the App's settings page (private Apps can't be looked up by slug).
# Precondition: main already contains the merged bootstrap (release.yml must exist on main — SETUP.md §2).
# dev : PR required, status checks "gates / pr" + "gates / governance" (strict), Code Owner review, stale approvals dismissed,
#       admins included, no force-push, no deletion.
# main: pushes restricted to the release GitHub App, linear history, admins included, no force-push/deletion.
#       (Restricting pushes to specific actors requires an organization-owned repo or GitHub's rulesets on
#        personal repos; on a personal repo this script falls back to a ruleset — see the end of the file.)
set -euo pipefail
repo="${1:?usage: $0 <owner>/<repo> <release-app-id>}"
app_id="${2:?usage: $0 <owner>/<repo> <release-app-id>}"
[[ "$app_id" =~ ^[0-9]+$ ]] || { echo "release-app-id must be the numeric App ID" >&2; exit 1; }
gh api "repos/$repo/contents/.github/workflows/release.yml?ref=main" >/dev/null 2>&1 || {
  echo "main does not contain .github/workflows/release.yml — fast-forward main to the bootstrap first (SETUP.md §2)" >&2; exit 1; }

echo "Protecting dev on $repo"
gh api -X PUT "repos/$repo/branches/dev/protection" --input - <<JSON
{
  "required_status_checks": { "strict": true, "checks": [ { "context": "gates / pr" }, { "context": "gates / governance" } ] },
  "enforce_admins": true,
  "required_pull_request_reviews": {
    "dismiss_stale_reviews": true,
    "require_code_owner_reviews": true,
    "required_approving_review_count": 0
  },
  "restrictions": null,
  "required_linear_history": false,
  "allow_force_pushes": false,
  "allow_deletions": false,
  "required_conversation_resolution": false
}
JSON

echo "Protecting main on $repo (ruleset: only the release app may update it)"
gh api -X POST "repos/$repo/rulesets" --input - <<JSON
{
  "name": "main: release app only",
  "target": "branch",
  "enforcement": "active",
  "conditions": { "ref_name": { "include": ["refs/heads/main"], "exclude": [] } },
  "bypass_actors": [ { "actor_id": $app_id, "actor_type": "Integration", "bypass_mode": "always" } ],
  "rules": [
    { "type": "update" },
    { "type": "deletion" },
    { "type": "non_fast_forward" },
    { "type": "required_linear_history" },
    { "type": "creation" }
  ]
}
JSON
echo "Protecting release tags (v*, rc/*): only the release app may create/update/delete them"
gh api -X POST "repos/$repo/rulesets" --input - <<JSON
{
  "name": "release tags: release app only",
  "target": "tag",
  "enforcement": "active",
  "conditions": { "ref_name": { "include": ["refs/tags/v*", "refs/tags/rc/*"], "exclude": [] } },
  "bypass_actors": [ { "actor_id": $app_id, "actor_type": "Integration", "bypass_mode": "always" } ],
  "rules": [ { "type": "creation" }, { "type": "update" }, { "type": "deletion" } ]
}
JSON
echo "Done. Verify with: tools/setup/verify_protection.sh $repo"
