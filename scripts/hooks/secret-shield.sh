#!/bin/sh
# zorganic-secret-shield
#
#   secret-shield.sh            (as .git/hooks/pre-commit) scan the STAGED diff
#   secret-shield.sh --worktree scan uncommitted work: `git diff HEAD` plus
#                               untracked text files (used by the swarm's
#                               Security step)
#
# Scans ADDED lines for credentials and private material and exits 1 if any
# are found. It never rewrites files: an automatic "replace with a
# placeholder" would commit a different file than the one you reviewed.
#
# Optional, local-only identity list: one literal string per line (your
# email, real name, machine name…) in .git/secret-shield-identity — that file
# lives inside .git and is never committed.
#
# Bypass a reviewed false positive: git commit --no-verify

set -u
mode=${1:---staged}
fail=0
report() { printf '  x %s\n' "$1"; fail=1; }

if [ "$mode" = "--worktree" ]; then
  names=$( { git diff HEAD --name-only --diff-filter=ACM 2>/dev/null; git ls-files --others --exclude-standard 2>/dev/null; } | sort -u)
  added=$(git diff HEAD -U0 --no-color --diff-filter=ACM 2>/dev/null | grep -E '^\+[^+]' || true)
  untracked=$(git ls-files --others --exclude-standard 2>/dev/null | head -400)
  for f in $untracked; do
    [ -f "$f" ] || continue
    sz=$(wc -c < "$f" 2>/dev/null || echo 0)
    [ "$sz" -gt 524288 ] && continue
    grep -Iq . "$f" 2>/dev/null || continue
    added="$added
$(sed 's/^/+/' "$f")"
  done
else
  names=$(git diff --cached --name-only --diff-filter=ACM)
  added=$(git diff --cached -U0 --no-color --diff-filter=ACM | grep -E '^\+[^+]' || true)
fi

# 1. Files that must never be committed.
for f in $names; do
  case "$f" in
    .env|*/.env|.env.*|*/.env.*|*.pem|*.p12|*.key|id_rsa|id_ed25519|*/id_rsa|*/id_ed25519|*.keychain*)
      case "$f" in *.example|*.sample|*.template) ;; *) report "$f: secret-bearing file type" ;; esac ;;
  esac
done

# 2. Secret patterns in added lines.
check() { # $1 label, $2 ERE
  hits=$(printf '%s\n' "$added" | grep -nE -- "$2" | head -3)
  [ -n "$hits" ] && report "$1" && printf '%s\n' "$hits" | sed -E 's/(.{0,12})([A-Za-z0-9_\-]{6})[A-Za-z0-9_\-]{8,}/\1\2…[masked]/g; s/^/      /' | cut -c1-140
}
check "Anthropic key"            'sk-ant-[A-Za-z0-9_-]{20,}'
check "OpenRouter key"           'sk-or-v1-[A-Za-z0-9]{20,}'
check "OpenAI-style key"         'sk-(proj-)?[A-Za-z0-9]{32,}'
check "Google API key"           'AIza[0-9A-Za-z_-]{35}'
check "AWS access key id"        'AKIA[0-9A-Z]{16}'
check "GitHub token"             '(ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{36}|github_pat_[A-Za-z0-9_]{60,}'
check "Slack token"              'xox[abprs]-[A-Za-z0-9-]{10,}'
check "Telegram bot token"       '[0-9]{8,10}:AA[A-Za-z0-9_-]{33}'
check "ElevenLabs/Notion secret" '(secret_|ntn_)[A-Za-z0-9]{40,}'
check "Private key block"        '-----BEGIN ([A-Z]+ )?PRIVATE KEY-----'
check "Private SSH key path"     '\.ssh/id_(rsa|ed25519|ecdsa|dsa)([^.]|$)'
check "Inline password/secret"   '(password|passwd|secret|api_?key|token)["'"'"' ]*[:=] *["'"'"'][^"'"'"' ]{8,}["'"'"']'
check "Connection string w/ password" '[a-z]+://[^:/ ]+:[^@/ ]{6,}@'

# 3. Local identity strings.
gd=$(git rev-parse --git-dir 2>/dev/null || echo .git)
idf="$gd/secret-shield-identity"
if [ -f "$idf" ]; then
  while IFS= read -r s; do
    [ -z "$s" ] && continue
    printf '%s\n' "$added" | grep -qF -- "$s" && report "identity string from $idf"
  done < "$idf"
fi

nfiles=$(printf '%s\n' "$names" | grep -c . || true)
nlines=$(printf '%s\n' "$added" | grep -c . || true)
if [ "$fail" -ne 0 ]; then
  printf 'zorganic-secret-shield: FOUND secrets in %s added lines across %s files.\n' "$nlines" "$nfiles"
  [ "$mode" = "--worktree" ] || printf 'Commit refused. Move the value to the Keychain or an untracked .env and commit a .env.example instead.\nReviewed false positive? git commit --no-verify\n'
  exit 1
fi
printf 'zorganic-secret-shield: clean — %s added lines across %s files scanned.\n' "$nlines" "$nfiles"
exit 0
