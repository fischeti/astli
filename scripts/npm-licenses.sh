#!/usr/bin/env bash
#
# Prints the licence of each npm package that the package in the current
# directory depends on, and so has in its bundle, each after its name. Needs
# npm, and the packages installed.

set -euo pipefail

npm ls --all --omit=dev --parseable | tail -n +2 | LC_ALL=C sort -u | while read -r dir; do
    licence=$(find "$dir" -maxdepth 1 -type f -iname 'licen[cs]e*' | head -n 1)
    if [[ -z $licence ]]; then
        echo "$dir has no licence file" >&2
        exit 1
    fi
    printf '%s\n%s\n\n' "$(printf '%.0s-' {1..80})" "${dir##*/node_modules/}"
    cat "$licence"
    printf '\n'
done
