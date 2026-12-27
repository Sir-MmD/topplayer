# TopPlayer

A video player for Linux and Windows with VR and 3D, written in Rust with Slint and libmpv.

![icon](packaging/topplayer.svg)

## Install

**One file for any Linux:** `packaging/static/build.sh` makes
`target/static/out/topplayer-VERSION-linux-x86_64`. With `aarch64` behind it, the same for ARM64.
mpv, ffmpeg and all media libraries are inside. It only needs glibc 2.35 or newer (Ubuntu 22.04,
Debian 12, Fedora 36), and uses the graphics driver and sound system that are there. Building it
needs podman and nothing else.

**One file for Windows 10 and 11:** `packaging/cross/build.sh windows x86_64` (or `aarch64`) makes
`target/cross/out/topplayer-VERSION-windows-x86_64.exe` on Linux. It needs nothing but Windows.

**macOS 11 or newer:** `packaging/cross/build.sh macos aarch64` (or `x86_64` for Intel) makes a zip
with `TopPlayer.app`. Before the first time, download `Xcode.xip` from Apple and run
`xtool xcode install Xcode.xip`. The app builds, but has not been started on a Mac yet. It is not
signed by a known developer: allow it once in System Settings, Privacy & Security.

Hand out the `licenses.txt` beside each file together with it.

**Arch Linux:** run `makepkg -si` in `packaging/arch`.

**From source:** TopPlayer needs Rust, libmpv 0.42, ffmpeg (with `ffprobe`), curl and OpenGL 3.3:

    cargo build --release -p topplayer
    target/release/topplayer FILE-OR-FOLDER

Optional programs: `yt-dlp` for web video, `whisper.cpp` for subtitles from speech, `openxr`
with SteamVR, Monado or WiVRn for a VR headset.

## Use

The right-click menu holds everything, F5 opens the preferences, and every key can be changed there.
The labels at the bottom left show how the file is decoded and what it holds. Click `H/W` or `S/W`
to switch between graphics card and processor.

VR and 3D formats are found from the file itself or from names such as `clip_180_LR.mp4` and
`film.HSBS.mkv`, or set from the menu. In VR, drag to look around and use the wheel to change the
view angle. `V` steps through VR formats, `J` through 3D formats, `Ctrl+Shift+V` shows the
picture in a VR headset and `Home` puts it in front of you again.

HDR films go to the screen as HDR when the desktop runs Wayland and HDR is on for that screen (in
KDE: System Settings, Display). The `HDR10` or `HLG` label then has a bright border.

A translation is one file: copy one from `crates/app/lang` to `lang/CODE.toml` in
`~/.config/topplayer`.

## Work on it

    cargo test --workspace

The VR tests compare the GPU output with ffmpeg. `tools/hidden.sh COMMAND` runs the player in an
invisible session, and `topplayer --help` lists the switches for scripted tests.
[docs/FEATURES.md](docs/FEATURES.md) says what is done, and what was tested how.

## License

GPL-3.0-only, see [LICENSE](LICENSE). It includes the Barlow font (SIL Open Font License) and the
[edge264](https://github.com/tvlabs/edge264) decoder (BSD 3-Clause).

TopPlayer is not connected to PotPlayer or Kakao.
