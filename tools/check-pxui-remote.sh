#!/bin/sh
# Refuses a pxui/ submodule commit that is not on the PXUI remote: a commit here that points at a PXUI commit nobody else
# can fetch does not build for anyone else. Part of 'make check'.
#   CODEVIEWER_OFFLINE=1 tools/check-pxui-remote.sh   skip (prints that nothing was verified)
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
sha=$(git -C "$root" rev-parse :pxui)
if [ "${CODEVIEWER_OFFLINE:-}" = 1 ]; then
    echo "pxui remote check SKIPPED (CODEVIEWER_OFFLINE=1): $sha is NOT verified against the PXUI remote"
    exit 0
fi
git -C "$root/pxui" cat-file -e "$sha^{commit}" 2>/dev/null ||
    { echo "pxui remote check: $sha is not in pxui/ (git submodule update --init pxui)" >&2; exit 1; }
git -C "$root/pxui" fetch --quiet origin ||
    { echo "pxui remote check: cannot reach the PXUI remote; set CODEVIEWER_OFFLINE=1 to skip when offline" >&2; exit 1; }
[ -n "$(git -C "$root/pxui" for-each-ref --contains "$sha" --format=x refs/remotes/origin)" ] ||
    { echo "pxui remote check: $sha is not on any PXUI remote branch; push pxui/ first, then commit the pointer" >&2; exit 1; }
echo "pxui remote check: $sha is on the PXUI remote"
