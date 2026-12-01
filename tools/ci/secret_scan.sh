#!/usr/bin/env bash
# G1.secret-scan: scan the full git history with gitleaks using the protected config in tools/ci/.
# A repo-root .gitleaks.toml / .gitleaksignore or inline `gitleaks:allow` cannot weaken it.
# Exit 78 (not executed) if gitleaks is missing.
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if ! command -v gitleaks >/dev/null 2>&1; then
  echo "NOT EXECUTED: gitleaks not installed (brew install gitleaks / see docs/FREE_TOOLCHAIN.md)" >&2
  exit 78
fi
if git grep -n -I "gitleaks""":allow -- . ':!tools/ci/secret_scan.sh'; then
  echo "FAIL: inline gitleaks allow-comments are not permitted (owner-approved exception needed)" >&2
  exit 1
fi
gitleaks git --redact --no-banner --exit-code 1 --config "$here/gitleaks.toml" --gitleaks-ignore-path "$here/gitleaks.ignore" .
