#!/bin/sh
# Shrinks a screenshot to a JPEG small enough to look at over a chat (development aid).
# usage: tools/view.sh in.png out.jpg [max_side] [quality]
set -eu
sips -Z "${3:-1500}" -s format jpeg -s formatOptions "${4:-70}" "$1" --out "$2" >/dev/null
