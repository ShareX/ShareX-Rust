#!/usr/bin/env bash
# Checks docs/rust/DIFFERENCES.md: every row is complete, IDs are unique, the Test cell names a function that exists
# under crates/, and every row sits in the one table (not below it, where Markdown shows it as a stray line). Usage: scripts/check-differences.sh [path-to-differences.md]. No network, no cargo.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
file="${1:-$root/docs/rust/DIFFERENCES.md}"
[ -f "$file" ] || { echo "check-differences: $file not found" >&2; exit 1; }

names=(ID Area Platform "C# behaviour" "Rust behaviour" Why PR Test)
errors=0
count=0
table_line=0
table_end=0
declare -A seen=()

fail() { echo "check-differences: $*" >&2; errors=$((errors + 1)); }

trim() { local s="$1"; s="${s#"${s%%[![:space:]]*}"}"; s="${s%"${s##*[![:space:]]}"}"; printf '%s' "$s"; }

lineno=0
while IFS= read -r line || [ -n "$line" ]; do
    lineno=$((lineno + 1))
    case "$line" in
        \|*) ;;
        *)
            # The first line that is not a row ends the table.
            [ "$table_line" -gt 0 ] && [ "$table_end" -eq 0 ] && table_end=$lineno
            continue
            ;;
    esac
    if [ "$table_end" -gt 0 ]; then
        row="${line#|}"
        fail "row at line $lineno ($(trim "${row%%|*}")): outside the table, which ends at line $table_end"
        continue
    fi
    table_line=$((table_line + 1))
    # The header and the separator row are the first two table lines.
    [ "$table_line" -le 2 ] && continue
    count=$((count + 1))

    row="${line#|}"; row="${row%|}"
    IFS='|' read -r -a cells <<< "$row"
    id="$(trim "${cells[0]:-}")"
    label="row at line $lineno${id:+ ($id)}"

    if [ "${#cells[@]}" -lt "${#names[@]}" ]; then
        fail "$label: ${#cells[@]} cells, expected ${#names[@]}"
        continue
    fi
    for i in "${!names[@]}"; do
        [ -n "$(trim "${cells[$i]}")" ] || fail "$label: empty ${names[$i]} cell"
    done

    if [ -n "$id" ]; then
        if [ -n "${seen[$id]:-}" ]; then
            fail "$label: duplicate ID $id (first at line ${seen[$id]})"
        fi
        seen[$id]="$lineno"
    fi

    test_cell="$(trim "${cells[7]}")"
    if [ -n "$test_cell" ]; then
        fn_name="${test_cell##*::}"
        if ! grep -rEq "fn[[:space:]]+${fn_name}[[:space:](<]" "$root/crates" --include='*.rs'; then
            fail "$label: test function '$fn_name' not found under crates/"
        fi
    fi
done < "$file"

if [ "$errors" -gt 0 ]; then
    echo "check-differences: $errors problem(s)" >&2
    exit 1
fi
echo "$count differences checked"
