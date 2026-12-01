#!/usr/bin/env bash
# Install a pinned, checksum-verified gitleaks into ~/.local/bin (Linux x64 CI runners).
set -euo pipefail
VERSION=8.30.1
SHA256=551f6fc83ea457d62a0d98237cbad105af8d557003051f41f3e7ca7b3f2470eb
tarball="gitleaks_${VERSION}_linux_x64.tar.gz"
tmp=$(mktemp -d)
curl -fsSL -o "$tmp/$tarball" "https://github.com/gitleaks/gitleaks/releases/download/v${VERSION}/${tarball}"
echo "${SHA256}  $tmp/$tarball" | sha256sum -c -
mkdir -p "$HOME/.local/bin"
tar -xzf "$tmp/$tarball" -C "$HOME/.local/bin" gitleaks
echo "$HOME/.local/bin" >> "${GITHUB_PATH:-/dev/null}"
"$HOME/.local/bin/gitleaks" version
