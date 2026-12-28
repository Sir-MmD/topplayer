#!/bin/bash
# Turn crates/app/media.txt into lists for installer.nsi: each_video, each_music and each_list run a
# macro for every file ending. Discs stay with Windows.
sed 's/#.*//' "$(dirname "$0")/../../crates/app/media.txt" | while read -r kind endings; do
    case $kind in video | music | list) ;; *) continue ;; esac
    echo "!macro each_$kind what text"
    for e in $endings; do echo "    !insertmacro \${what} $kind \"\${text}\" $e"; done
    echo "!macroend"
done
