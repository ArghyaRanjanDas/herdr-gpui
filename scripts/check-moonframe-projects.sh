#!/bin/sh
# Exercise the stock Moonframe mods with a synthetic local project.
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
app="$root/crates/sheprd-gpui/moonframe"
fixture=$(mktemp -d)
trap 'rm -rf "$fixture"' EXIT
{
    for pair in 'groups worktrees' 'details details'; do
        set -- $pair
        printf 'local %s = (function()\n' "$1"
        cat "$app/app/mods/$2/main.luau"
        printf '\nend)()\n'
    done
    cat "$app/tests/projects.luau"
} > "$fixture/main.luau"
"${MOONFRAME_BIN:-moonframe}" --no-user --check "$fixture"
