#!/usr/bin/env bash
# Puts the C# Avalonia app, the visual and behavioural reference, at legacy/ (git-ignored), from the commit named in
# scripts/legacy.rev. The repository no longer tracks legacy/; that commit still has it, so this needs no other
# repository: it fetches the one commit when the clone lacks it, then writes its legacy/ tree out.
#
# Usage: scripts/fetch-legacy.sh
#
# Run it again after scripts/legacy.rev changes: it writes the new commit's files and deletes the ones the previous
# commit had and the new one does not. Anything else in legacy/ (the C# build output, bin/ and obj/) is left alone.
# legacy/.rev records the commit it came from.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

rev=$(tr -d '[:space:]' < scripts/legacy.rev)
old=$( { tr -d '[:space:]' < legacy/.rev; } 2>/dev/null || true)
# legacy/.rev alone is not enough: checking out an older branch (which tracked legacy/) and back deletes the files
# and leaves it behind.
if [ "$old" = "$rev" ] && [ -f legacy/ShareX.sln ] && [ -f legacy/ShareX.UploadersLib/UploadersConfig.cs ]; then
  echo "fetch-legacy: legacy/ is already at ${rev:0:12}"
  exit 0
fi
if ! git cat-file -e "$rev^{commit}" 2>/dev/null; then
  echo "fetch-legacy: fetching ${rev:0:12} from origin"
  # Only a clone that is already shallow (CI) fetches shallow: --depth would make a full clone shallow.
  if [ "$(git rev-parse --is-shallow-repository)" = true ]; then
    git fetch --quiet --no-tags --depth=1 origin "$rev"
  else
    git fetch --quiet --no-tags origin "$rev"
  fi
fi
git cat-file -e "$rev:legacy" 2>/dev/null || { echo "fetch-legacy: ${rev:0:12} has no legacy/ folder" >&2; exit 1; }

# Files of the previous commit that the new one no longer has.
if [ -n "$old" ] && [ "$old" != "$rev" ] && git cat-file -e "$old:legacy" 2>/dev/null; then
  comm -23 <(git ls-tree -r --name-only "$old" -- legacy | LC_ALL=C sort) \
           <(git ls-tree -r --name-only "$rev" -- legacy | LC_ALL=C sort) |
    while IFS= read -r gone; do rm -f -- "$gone"; done
fi

# `git archive` applies the checkout's line ending rules (.gitattributes, core.autocrlf), as a checkout would.
git archive --format=tar "$rev" legacy | tar -xf -
printf '%s\n' "$rev" > legacy/.rev
echo "fetch-legacy: legacy/ is at ${rev:0:12} ($(git ls-tree -r --name-only "$rev" -- legacy | wc -l | tr -d ' ') files)"
