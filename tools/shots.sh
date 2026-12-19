#!/bin/sh
# Regenerates docs/*.png: every panel and every map level, light and dark, from a checkout of a public repository
# (the ones checked in show github.com/olegpustovit/pxui). Each picture is the real app drawing into a hidden window.
# usage: tools/shots.sh <repository> [binary]
set -eu
repo=$1
bin=${2:-target/debug/codeviewer}
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
export CODEVIEWER_DATA="$tmp/data"
mkdir -p "$root/docs"

shot() { # shot <name> <size> <script>
    for theme in light dark; do
        "$bin" "$repo" --$theme --size "$2" --shot "$tmp/shot.png" --script "$3" >/dev/null
        # the app writes uncompressed 2x PNGs; the docs keep them at 1x, compressed
        sips -Z "${2%x*}" -s format png "$tmp/shot.png" --out "$root/docs/$1-$theme.png" >/dev/null
    done
}

shot map-1-whole    1440x900  'panels:map'
shot map-2-blocks   1440x900  'panels:map; select:frame; zoom:1.6'
shot map-3-bars     1440x900  'panels:map; select:frame; zoom:3.4'
shot map-4-text     1440x900  'panels:map; select:frame; zoom:7'
shot map-5-code     1440x900  'panels:map; select:frame; zoom:13'
shot panels         1920x1080 'panels:tree,map,flow,source; select:frame'
shot tree-source    1440x900  'panels:tree,source; select:text_spans'
shot flow-source    1440x900  'panels:flow,source; select:button_call; flowdepth:4'
shot jump           1440x900  'panels:map,source; jump:frame'
shot review         1440x900  'panels:tree,map,source; review:5; stop:1'
shot project        1440x900  'panels:map; project'
# last: it leaves a note behind in the throwaway data directory
shot notes          1440x900  'panels:map,source; select:frame; note:does this need to be public?; savenote; notes'
