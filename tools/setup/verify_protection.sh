#!/usr/bin/env bash
# Read-only check of branch protection (Claude may run this). Exit 0 only if everything required is in place.
#   tools/setup/verify_protection.sh <owner>/<repo>
set -euo pipefail
repo="${1:?usage: $0 <owner>/<repo>}"
fail=0
ok()  { echo "  ok   $*"; }
bad() { echo "  FAIL $*"; fail=1; }

echo "dev:"
if p=$(gh api "repos/$repo/branches/dev/protection" 2>/dev/null); then
  jq -e '.required_status_checks.checks[]? | select(.context == "gates / pr")' <<<"$p" >/dev/null \
    && ok 'required check "gates / pr"' || bad 'required check "gates / pr" missing'
  [ "$(jq -r '.required_pull_request_reviews.require_code_owner_reviews' <<<"$p")" = true ] \
    && ok "code owner review required" || bad "code owner review not required"
  [ "$(jq -r '.required_pull_request_reviews.dismiss_stale_reviews' <<<"$p")" = true ] \
    && ok "stale approvals dismissed" || bad "stale approvals not dismissed"
  [ "$(jq -r '.enforce_admins.enabled' <<<"$p")" = true ] && ok "admins included" || bad "admins not included"
  [ "$(jq -r '.allow_force_pushes.enabled' <<<"$p")" = false ] && ok "force-push blocked" || bad "force-push allowed"
  [ "$(jq -r '.allow_deletions.enabled' <<<"$p")" = false ] && ok "deletion blocked" || bad "deletion allowed"
else
  bad "no branch protection on dev (or no permission to read it)"
fi

echo "main:"
rules=$(gh api "repos/$repo/rules/branches/main" 2>/dev/null || echo "[]")
for r in update deletion non_fast_forward required_linear_history; do
  jq -e --arg r "$r" '.[] | select(.type == $r)' <<<"$rules" >/dev/null && ok "rule $r" || bad "rule $r missing"
done

echo "CODEOWNERS:"
if co=$(gh api "repos/$repo/contents/.github/CODEOWNERS?ref=dev" --jq .content 2>/dev/null | base64 -d); then
  grep -q '@OWNER' <<<"$co" && bad "CODEOWNERS still contains the @OWNER placeholder" || ok "owner set"
  errs=$(gh api "repos/$repo/codeowners/errors?ref=dev" --jq '.errors | length' 2>/dev/null || echo "?")
  [ "$errs" = "0" ] && ok "no CODEOWNERS errors" || bad "CODEOWNERS errors: $errs"
else
  bad ".github/CODEOWNERS not found on dev"
fi

echo "variables:"
gh api "repos/$repo/actions/variables/STRIKE_OWNER" --jq .value >/dev/null 2>&1 \
  && ok "STRIKE_OWNER set" || bad "repository variable STRIKE_OWNER missing (pr.yml can't detect owner approval)"

exit $fail
