#!/usr/bin/env bash
# Puts the C# Avalonia app, the visual and behavioural reference, at legacy/ (git-ignored), from the commit named in
# scripts/legacy.rev. The repository no longer tracks legacy/; that commit still has it, so this needs no other
# repository: it fetches the one commit when a shallow or older clone lacks it, then writes its legacy/ tree out.
#
# Usage: scripts/fetch-legacy.sh
#
# Run it again after scripts/legacy.rev changes. It writes over the files it brings and deletes nothing, so the C#
# build output in legacy/ (bin/, obj/) survives; remove legacy/ first for a clean copy. legacy/.rev records the
# commit it came from.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

rev=$(tr -d '[:space:]' < scripts/legacy.rev)
if [ -f legacy/.rev ] && [ "$(tr -d '[:space:]' < legacy/.rev)" = "$rev" ]; then
  echo "fetch-legacy: legacy/ is already at ${rev:0:12}"
  exit 0
fi
if ! git cat-file -e "$rev^{commit}" 2>/dev/null; then
  echo "fetch-legacy: fetching ${rev:0:12} from origin"
  git fetch --quiet --no-tags --depth=1 origin "$rev"
fi
git cat-file -e "$rev:legacy" 2>/dev/null || { echo "fetch-legacy: ${rev:0:12} has no legacy/ folder" >&2; exit 1; }

# `git archive` applies the checkout's line ending rules (.gitattributes, core.autocrlf), as a checkout would.
git archive --format=tar "$rev" legacy | tar -xf -
printf '%s\n' "$rev" > legacy/.rev
echo "fetch-legacy: legacy/ is at ${rev:0:12} ($(git ls-tree -r --name-only "$rev" -- legacy | wc -l | tr -d ' ') files)"
