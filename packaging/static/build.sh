#!/bin/bash
# Build one file that runs on its own: mpv, ffmpeg and the media libraries are inside.
# Usage: packaging/static/build.sh [x86_64|aarch64]     Needs podman (or DOCKER=docker).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
arch=${1:-$(uname -m)}
tool=${DOCKER:-podman}
work=$repo/target/static
mkdir -p "$work/src"
while read -r name sum url; do
    file=$work/src/$name
    if [ ! -s "$file" ]; then
        curl -sSfL --retry 3 -o "$file.part" "$url"
        mv "$file.part" "$file"
    fi
    echo "$sum  $file" | sha256sum -c --quiet
done < "$here/sources.txt"
placebo=275f7dea27924cdd34ab2e6c20e448b6bc4fab65
if [ ! -d "$work/src/libplacebo" ]; then
    git clone -q --recursive https://github.com/haasn/libplacebo.git "$work/src/libplacebo"
    git -C "$work/src/libplacebo" checkout -q "$placebo"
    git -C "$work/src/libplacebo" submodule -q update --init --recursive
fi
[ "$(git -C "$work/src/libplacebo" rev-parse HEAD)" = "$placebo" ]
"$tool" build -q -t topplayer-static -f "$here/Containerfile" "$here" >/dev/null
"$tool" run --rm -v "$repo:/repo:ro" -v "$work:/work" topplayer-static bash /repo/packaging/static/inside.sh "$arch"
echo
echo "Done. The release files:"
ls -1sh "$work"/out/topplayer-*-linux-"$arch" "$work"/out/topplayer-*-licenses.txt
