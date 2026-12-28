# Building TopPlayer

## For your own machine

TopPlayer needs Rust, libmpv 0.42, ffmpeg (with `ffprobe`), curl and OpenGL 3.3:

    cargo build --release -p topplayer
    target/release/topplayer FILE-OR-FOLDER

Optional programs: `yt-dlp` for web video, `whisper.cpp` for subtitles from speech, `openxr`
with SteamVR, Monado or WiVRn for a VR headset.

**Arch Linux:** `makepkg -si` in `packaging/arch` builds and installs a package.

## The release files

All of them are built on Linux with podman and nothing else.

**One file for any Linux:** `packaging/static/build.sh` makes
`target/static/out/topplayer-VERSION-linux-x86_64`. With `aarch64` behind it, the same for ARM64.
mpv, ffmpeg and all media libraries are inside. It only needs glibc 2.35 or newer, and uses the
graphics driver and sound system that are there.

**An installer for Windows 10 and 11:** `packaging/cross/build.sh windows x86_64` (or `aarch64`) makes
`target/cross/out/topplayer-VERSION-windows-x86_64-setup.exe`. The installer itself is
`packaging/windows/installer.nsi`. It knows `/S` for no windows and `/D=FOLDER` for the place.

**macOS 11 or newer:** `packaging/cross/build.sh macos aarch64` (or `x86_64` for Intel) makes a zip
with `TopPlayer.app`. Before the first time, download `Xcode.xip` from Apple and run
`xtool xcode install Xcode.xip`. The app is not signed by a known developer.

`packaging/decoders.sh` builds the decoders that ffmpeg does not have itself, and
`packaging/mpv-dolby-vision.patch` teaches mpv the colors of Dolby Vision profile 5. A package that uses
the system's mpv and ffmpeg has what these bring.

`sources.txt` beside each script names the exact source of every library inside. Hand out the
`licenses.txt` that is built with each file together with it.

**Icons:** `packaging/icons/make.py` makes the Windows and Mac icons and the pictures of the installer
from `packaging/topplayer.svg`.

**A release:** the player looks at the newest release on GitHub and takes the file that ends in
`-linux-ARCH` or `-windows-ARCH-setup.exe`. It shows the part of the release text under
`## What's new`. To try this without a release, set `TOPPLAYER_UPDATES` to the address of a local
server (`http://127.0.0.1:PORT/...`) that answers like GitHub does.

## Tests

    cargo test --workspace

The VR tests compare the GPU output with ffmpeg. `tools/hidden.sh COMMAND` runs the player in an
invisible KDE session, `tools/tests/clips.sh FOLDER` makes the clips for it, and
`topplayer --help` lists the switches for scripted tests. [FEATURES.md](FEATURES.md) says what is
done, and what was tested how.

## Translations

A translation is one file: copy one from `crates/app/lang` to `lang/CODE.toml` in
`~/.config/topplayer`. A test finds missing texts in the built-in ones.
