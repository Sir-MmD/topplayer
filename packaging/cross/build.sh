#!/bin/bash
# Build TopPlayer for Windows or macOS on Linux. mpv, ffmpeg and the media libraries are inside.
# Usage: packaging/cross/build.sh windows|macos [x86_64|aarch64]     Needs podman (or DOCKER=docker).
#
# macOS also needs Apple's Xcode, installed with `xtool xcode install Xcode.xip`, or its place in
# XTL_XCODE_APP. Apple's license decides on which computers its SDK may be used.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
system=${1:-windows} arch=${2:-x86_64}
tool=${DOCKER:-podman}
work=$repo/target/cross
extra=()
case $system in
    windows) ;;
    macos)
        xcode=${XTL_XCODE_APP:-}
        if [ -z "$xcode" ]; then xcode=$(find "${XDG_CONFIG_HOME:-$HOME/.config}" "${XDG_DATA_HOME:-$HOME/.local/share}" "$HOME/.xtool" "$HOME/.swiftpm" -maxdepth 6 -name 'Xcode*.app' 2>/dev/null | head -1 || true); fi
        if [ ! -d "$xcode/Contents/Developer" ]; then
            echo "Xcode is missing. Download Xcode.xip from https://developer.apple.com/download/all/?q=Xcode and run: xtool xcode install Xcode.xip" >&2
            exit 1
        fi
        extra=(-v "$(realpath "$xcode"):/xcode:ro") ;;
    *) echo "Unknown system: $system. Linux has packaging/static/build.sh." >&2; exit 1 ;;
esac
case $arch in x86_64|aarch64) ;; *) echo "Unknown processor type: $arch" >&2; exit 1 ;; esac
mkdir -p "$work/src"
# Libraries that the Linux file holds as well come from the same list.
cat "$here/sources.txt" "$here/../static/sources.txt" | while read -r name sum url; do
    file=$work/src/$name
    if [ ! -s "$file" ]; then
        if [ -s "$repo/target/static/src/$name" ]; then cp "$repo/target/static/src/$name" "$file"; else curl -sSfL --retry 3 -o "$file.part" "$url"; mv "$file.part" "$file"; fi
    fi
    echo "$sum  $file" | sha256sum -c --quiet
done
from_git() { # NAME COMMIT URL
    local dir=$work/src/$1
    if [ ! -d "$dir" ]; then
        git clone -q --recursive "$3" "$dir"
        git -C "$dir" checkout -q "$2"
        git -C "$dir" submodule -q update --init --recursive
    fi
    [ "$(git -C "$dir" rev-parse HEAD)" = "$2" ]
}
from_git libplacebo 275f7dea27924cdd34ab2e6c20e448b6bc4fab65 https://github.com/haasn/libplacebo.git
from_git zimg f819b14e8f39d1282400b0d9543e8ef73c1b2bbd https://github.com/sekrit-twc/zimg.git
"$tool" build -q -t topplayer-cross -f "$here/Containerfile" "$here" >/dev/null
"$tool" run --rm -v "$repo:/repo:ro" -v "$work:/work" "${extra[@]}" topplayer-cross bash /repo/packaging/cross/inside.sh "$system" "$arch"
echo
echo "Done. The release files:"
ls -1sh "$work"/out/topplayer-*-"$system"-"$arch"* "$work"/out/topplayer-*-"$system"-licenses.txt
