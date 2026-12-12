#!/usr/bin/env bash
# Detect changes to the legacy/ reference files we already matched. See docs/rust/LEGACY-DRIFT.md.
# The reference is legacy/ at the commit in scripts/legacy.rev (the repository no longer tracks legacy/).
# Fingerprint of an area at <rev>: LC_ALL=C sort of `git ls-tree -r <rev> -- <paths>` piped to `git hash-object --stdin`.
# Local git only, no cargo; it fetches the scripts/legacy.rev commit from origin when the clone lacks it.
set -u
cd "$(git rev-parse --show-toplevel)" || exit 2
JSON=docs/rust/legacy-fingerprints.json
FEATURES=docs/rust/FEATURES.md
US=$'\x1f'
REF=$(tr -d '[:space:]' < scripts/legacy.rev)
# The pinned commit, fetched when the clone lacks it (shallow only when the clone already is).
need_ref() {
  git cat-file -e "$REF^{commit}" 2>/dev/null && return 0
  local depth=(); [ "$(git rev-parse --is-shallow-repository)" = true ] && depth=(--depth=1)
  git fetch --quiet --no-tags "${depth[@]}" origin "$REF" || { echo "legacy-drift: cannot fetch $REF" >&2; exit 2; }
}

if command -v python3 >/dev/null; then ENGINE=py
elif command -v jq >/dev/null; then ENGINE=jq
else echo "legacy-drift: need python3 or jq" >&2; exit 2; fi

# rows: id TAB name TAB hash TAB compared TAB paths(US-joined)
rows() {
  if [ $ENGINE = py ]; then
    python3 -I -c '
import json,sys
sys.stdout.reconfigure(newline="\n")  # Windows Python would end each row in CR.
for a in json.load(open(sys.argv[1]))["areas"]:
    print("\t".join([a["id"],a["name"],a["hash"],a["compared"],"\x1f".join(a["legacy"])]))' "$JSON"
  else
    jq -r '.areas[]|[.id,.name,.hash,.compared,(.legacy|join("\u001f"))]|@tsv' "$JSON"
  fi
}
# set_area id name hash date paths(US-joined): replace or append
set_area() {
  if [ $ENGINE = py ]; then
    python3 -I -c '
import json,sys
f,i,n,h,d,p=sys.argv[1:7]
j=json.load(open(f))
for a in j["areas"]:
    if a["id"]==i:
        a["hash"]=h; a["compared"]=d
        if n: a["name"]=n
        if p: a["legacy"]=p.split("\x1f")
        break
else:
    j["areas"].append({"id":i,"name":n,"legacy":p.split("\x1f"),"hash":h,"compared":d})
json.dump(j,open(f,"w"),indent=2,ensure_ascii=False); open(f,"a").write("\n")' "$JSON" "$1" "$2" "$3" "$4" "$5"
  else
    local t; t=$(mktemp)
    jq --arg i "$1" --arg n "$2" --arg h "$3" --arg d "$4" --arg p "$5" '
      (.areas|map(.id)|index($i)) as $ix
      | if $ix==null then .areas += [{id:$i,name:$n,legacy:($p|split("\u001f")),hash:$h,compared:$d}]
        else .areas[$ix] |= (.hash=$h | .compared=$d | (if $n!="" then .name=$n else . end) | (if $p!="" then .legacy=($p|split("\u001f")) else . end)) end' "$JSON" >"$t" && mv "$t" "$JSON"
  fi
}

# digest <rev> <paths(US-joined)> -> hash on stdout, empty+status 1 when no files exist at rev
digest() {
  local rev=$1 IFS=$US; local -a p; read -r -a p <<<"$2"
  local out; out=$(git ls-tree -r "$rev" -- "${p[@]}" 2>/dev/null | LC_ALL=C sort)
  [ -n "$out" ] || return 1
  printf '%s\n' "$out" | git hash-object --stdin
}

feature_warn() {
  [ -f "$FEATURES" ] || return 0
  grep -qE "^\| $1 \|" "$FEATURES" || echo "warning: id $1 not found in $FEATURES" >&2
}

cmd_list() { rows | while IFS=$'\t' read -r id name hash date paths; do echo "$id  $date  ${hash:0:10}  $name  [${paths//$US/, }]"; done; }

cmd_check() {
  need_ref
  local fail=0 drift=0
  while IFS=$'\t' read -r id name hash date paths; do
    feature_warn "$id"
    local cur; cur=$(digest "$REF" "$paths") || { echo "$id  DRIFT  legacy paths no longer exist at ${REF:0:9} ($name)"; drift=1; continue; }
    if [ "$cur" = "$hash" ]; then echo "$id  OK  $name"; continue; fi
    local IFS=$US; local -a p; read -r -a p <<<"$paths"; IFS=$' \t\n'
    local c found=""
    while read -r c; do
      [ "$(digest "$c" "$paths")" = "$hash" ] && { found=$c; break; }
    done < <(git log --format=%H "$REF" -- "${p[@]}")
    drift=1
    if [ -z "$found" ]; then echo "$id  DRIFT  hash unknown (recorded $date; no commit of these paths matches it) ($name)"; continue; fi
    local files n; files=$(git diff --name-only "$found" "$REF" -- "${p[@]}"); n=$(printf '%s\n' "$files" | grep -c .)
    echo "$id  DRIFT  $n changed legacy file(s) since ${found:0:9} ($name): $(printf '%s\n' "$files" | head -3 | paste -sd' ')$([ "$n" -gt 3 ] && echo ' ...')"
    git diff --stat "$found" "$REF" -- "${p[@]}" | tail -1 | sed 's/^/        /'
  done < <(rows)
  [ "${1:-}" = "--fail" ] && [ $drift = 1 ] && fail=1
  return $fail
}

today() { date +%F; }

cmd_record() {
  local id=${1:?usage: record <id>} row
  row=$(rows | awk -F'\t' -v i="$id" '$1==i') || true
  [ -n "$row" ] || { echo "unknown area $id (use add)" >&2; exit 2; }
  IFS=$'\t' read -r _ _ _ _ paths <<<"$row"
  need_ref
  local h; h=$(digest "$REF" "$paths") || { echo "no legacy files at ${REF:0:9} for $id" >&2; exit 2; }
  set_area "$id" "" "$h" "$(today)" ""
  echo "$id recorded ${h:0:10} $(today)"
}

cmd_add() {
  local id=${1:?usage: add <id> "<name>" <legacy-path>...} name=${2:?name}; shift 2
  [ $# -gt 0 ] || { echo "need at least one legacy path" >&2; exit 2; }
  rows | awk -F'\t' -v i="$id" '$1==i{f=1} END{exit !f}' && { echo "area $id exists (use record)" >&2; exit 2; }
  feature_warn "$id"
  need_ref
  local IFS=$US; local paths="$*"; IFS=$' \t\n'
  local h; h=$(digest "$REF" "$paths") || { echo "no files under the given paths at ${REF:0:9}" >&2; exit 2; }
  set_area "$id" "$name" "$h" "$(today)" "$paths"
  echo "$id added ${h:0:10} $(today)"
}

case "${1:-}" in
  check) shift; cmd_check "${1:-}" ;;
  record) shift; cmd_record "$@" ;;
  add) shift; cmd_add "$@" ;;
  list) cmd_list ;;
  *) echo "usage: legacy-drift.sh check [--fail] | record <id> | add <id> \"<name>\" <legacy-path>... | list" >&2; exit 2 ;;
esac
