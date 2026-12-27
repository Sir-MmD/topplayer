#!/bin/bash
# Run a command inside an invisible KDE session, away from the real desktop, mouse and message bus.
# Usage: tools/hidden.sh COMMAND [ARGS]
set -u
if [ -z "${TOPPLAYER_PRIVATE_BUS:-}" ]; then
    # A bus of its own keeps media controls and window scripts away from the real desktop.
    # It starts no services, so desktop portals stay out of it as well.
    conf=$(mktemp)
    cat >"$conf" <<'XML'
<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy>
</busconfig>
XML
    TOPPLAYER_PRIVATE_BUS=$conf exec dbus-run-session --config-file="$conf" -- "$0" "$@"
fi
socket="topplayer-test-$$"
KWIN_WAYLAND_NO_PERMISSION_CHECKS=1 kwin_wayland --virtual --width "${WIDTH:-1920}" --height "${HEIGHT:-1080}" --no-lockscreen --no-global-shortcuts --socket "$socket" >/tmp/"$socket".log 2>&1 &
kwin=$!
trap 'kill $kwin 2>/dev/null; wait $kwin 2>/dev/null; rm -f /tmp/$socket.log "$TOPPLAYER_PRIVATE_BUS"' EXIT
for _ in $(seq 50); do [ -S "$XDG_RUNTIME_DIR/$socket" ] && break; sleep 0.1; done
if [ ! -S "$XDG_RUNTIME_DIR/$socket" ]; then
    echo "The hidden session did not start:" >&2; tail -5 /tmp/"$socket".log >&2; exit 1
fi
# DISPLAY is cleared so nothing can fall back to the real desktop.
env -u DISPLAY WAYLAND_DISPLAY="$socket" "$@"
