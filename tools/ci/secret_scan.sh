#!/usr/bin/env bash
# G1.secret-scan: scan the full git history with gitleaks. Exit 78 (not executed) if gitleaks is missing.
set -euo pipefail
if ! command -v gitleaks >/dev/null 2>&1; then
  echo "NOT EXECUTED: gitleaks not installed (brew install gitleaks / see docs/FREE_TOOLCHAIN.md)" >&2
  exit 78
fi
gitleaks git --redact --no-banner --exit-code 1 .
