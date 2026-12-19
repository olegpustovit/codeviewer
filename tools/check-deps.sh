#!/bin/sh
# The boundary with PXUI: codeviewer names only PXUI's public, host and open crates, never anything under crates/private,
# and never links PXUI statically (the binary loads libpxui, the stable ABI). Part of 'make check'.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
bad=0
for manifest in "$root"/Cargo.toml "$root"/crates/*/Cargo.toml; do
    if grep -n 'crates/private' "$manifest"; then
        echo "$manifest: names a private PXUI crate" >&2; bad=1
    fi
    if grep -n 'pxui.*features.*"static"' "$manifest"; then
        echo "$manifest: links PXUI statically" >&2; bad=1
    fi
done
[ "$bad" = 0 ] && echo "dependency check: PXUI is used through its public, host and open crates only"
exit $bad
