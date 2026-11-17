#!/bin/sh
# Install the secret-shield pre-commit hook into this repository.
set -eu
root=$(git rev-parse --show-toplevel)
hooks=$(git rev-parse --git-path hooks)
mkdir -p "$hooks"
if [ -f "$hooks/pre-commit" ] && ! grep -q zorganic-secret-shield "$hooks/pre-commit"; then
  echo "An unrelated pre-commit hook exists at $hooks/pre-commit — not overwriting." >&2
  exit 1
fi
cp "$root/scripts/hooks/secret-shield.sh" "$hooks/pre-commit"
chmod +x "$hooks/pre-commit"
echo "installed zorganic-secret-shield → $hooks/pre-commit"
