#!/bin/bash
# Run a command inside an invisible KDE session, away from the real desktop and mouse.
# Usage: tools/hidden.sh COMMAND [ARGS]
set -u
socket="topplayer-test-$$"
kwin_wayland --virtual --width 1920 --height 1080 --no-lockscreen --no-global-shortcuts --socket "$socket" >/tmp/"$socket".log 2>&1 &
kwin=$!
trap 'kill $kwin 2>/dev/null; wait $kwin 2>/dev/null; rm -f /tmp/$socket.log' EXIT
for _ in $(seq 50); do [ -S "$XDG_RUNTIME_DIR/$socket" ] && break; sleep 0.1; done
if [ ! -S "$XDG_RUNTIME_DIR/$socket" ]; then
    echo "The hidden session did not start:" >&2; tail -5 /tmp/"$socket".log >&2; exit 1
fi
# DISPLAY is cleared so nothing can fall back to the real desktop.
env -u DISPLAY WAYLAND_DISPLAY="$socket" "$@"
