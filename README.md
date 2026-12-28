<div align="center">

<img src="packaging/topplayer.svg" width="128" alt="TopPlayer logo">

# TopPlayer

**A video player for people who want every control, with VR and 3D built in.**

Linux, Windows and macOS. Written in Rust with Slint and libmpv.

![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-FF2F4B)
![Platforms: Linux, Windows, macOS](https://img.shields.io/badge/platforms-Linux%20%7C%20Windows%20%7C%20macOS-00C8E8)
![Written in Rust](https://img.shields.io/badge/written%20in-Rust-17151F)

[Download](#download) · [Features](#features) · [Keys](#keys) · [Build](docs/BUILDING.md) · [Feature checklist](docs/FEATURES.md)

<img src="docs/images/player.webp" alt="A film playing in TopPlayer, with the playlist open and a thumbnail over the seek bar">

</div>

## Download

Version **0.1.1**. Each file holds everything it needs, so there are no codec packs or filters to look for.

| | Platform | Processor | Download | Size |
|:-:|---|---|---|--:|
| <img src="docs/icons/linux.svg" width="24" alt=""> | **Linux** | Intel, AMD (x86-64) | [topplayer-0.1.1-linux-x86_64](https://github.com/Sir-MmD/topplayer/releases/download/v0.1.1/topplayer-0.1.1-linux-x86_64) | 119 MB |
| <img src="docs/icons/linux.svg" width="24" alt=""> | **Linux** | ARM64 | [topplayer-0.1.1-linux-aarch64](https://github.com/Sir-MmD/topplayer/releases/download/v0.1.1/topplayer-0.1.1-linux-aarch64) | 105 MB |
| <img src="docs/icons/windows.svg" width="24" alt=""> | **Windows 10, 11** | Intel, AMD (x86-64) | [topplayer-0.1.1-windows-x86_64-setup.exe](https://github.com/Sir-MmD/topplayer/releases/download/v0.1.1/topplayer-0.1.1-windows-x86_64-setup.exe) | 24 MB |
| <img src="docs/icons/windows.svg" width="24" alt=""> | **Windows 11** | ARM64 | [topplayer-0.1.1-windows-aarch64-setup.exe](https://github.com/Sir-MmD/topplayer/releases/download/v0.1.1/topplayer-0.1.1-windows-aarch64-setup.exe) | 21 MB |
| <img src="docs/icons/apple.svg" width="24" alt=""> | **macOS 11+** | Apple silicon | [topplayer-0.1.1-macos-aarch64.zip](https://github.com/Sir-MmD/topplayer/releases/download/v0.1.1/topplayer-0.1.1-macos-aarch64.zip) | 29 MB |
| <img src="docs/icons/apple.svg" width="24" alt=""> | **macOS 11+** | Intel | [topplayer-0.1.1-macos-x86_64.zip](https://github.com/Sir-MmD/topplayer/releases/download/v0.1.1/topplayer-0.1.1-macos-x86_64.zip) | 33 MB |

> [!NOTE]
> TopPlayer is young. It is developed and tested on Linux x86-64. The Windows x86-64 installer and
> player were tested in Wine and the Linux ARM64 file in an emulator. The Windows ARM64 and macOS files
> are built but have not been run yet. Reports from real machines are welcome in the
> [issues](https://github.com/Sir-MmD/topplayer/issues).

### First start

**Linux** needs glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36). Make the file executable and
run it. `--install` adds it to your app menu with its icon, `--uninstall` takes it out again:

```sh
chmod +x topplayer-0.1.1-linux-x86_64
./topplayer-0.1.1-linux-x86_64 --install
```

**Windows:** the installer lets you choose the folder, the shortcuts, and which file types TopPlayer
is offered for. It may show a SmartScreen notice first, because it is not signed: choose *More info*,
then *Run anyway*. The last page can open the Windows settings, where you make it the default player.

**macOS** stops the first start, because the app is not signed by a known developer. Allow it once in
*System Settings, Privacy & Security, Open Anyway*.

<img src="docs/icons/arch.svg" width="16" alt=""> **Arch Linux**, as a package: clone this repository
and run `makepkg -si` in `packaging/arch`.

### Updates

TopPlayer asks GitHub for the newest version each time it starts and tells you when there is one.
*Update now* downloads it, checks it and puts it in place on Windows and Linux; on macOS, and in a
package, it opens the download page. *Don't show this again* turns the question off, and the *Updates*
page of the preferences turns it on again or looks right away.

## Features

### VR and 3D

<img src="docs/images/vr.webp" alt="Looking around in a 360 degree video, with the VR controls open">

- 360° and 180° video, fisheye lenses, cube maps and equi-angular cube maps
- 3D films side by side or top and bottom, spatial video (MV-HEVC) and 3D Blu-ray copies (MVC)
- 3D output for one eye, side by side, top and bottom, interleaved and checkerboard screens, shutter
  glasses, and 14 anaglyph modes for colored glasses
- VR headsets through OpenXR (Linux and Windows): VR video all around you, flat and 3D films on a
  cinema screen
- Look around with mouse, keys or gamepad, set view angle, tilt and depth
- Little planet and four camera views
- Formats are recognized from the file or its name

| Little planet | Every 3D output in the menu |
|:-:|:-:|
| <img src="docs/images/planet.webp" alt="A 360 degree video shown as a little planet"> | <img src="docs/images/menu.webp" alt="The right-click menu with the list of 3D outputs"> |

### Playback

- Nearly every video and music format, decoded on the graphics card or the processor: from old
  RealMedia, DivX and tracker music to H.266, AV1, EVC, JPEG XL and Dolby Vision. The
  [checklist](docs/FEATURES.md#formats) names the few that are missing
- Seek thumbnails of the exact frame, chapters, bookmarks, resume where you stopped
- Speed, section repeat, single frames, three adjustable skips, go to a time
- Several playlists with search, sorting, shuffle and repeat
- DVD with menus, Blu-ray folders, webcams, web video (with `yt-dlp`), network folders (HTTP, WebDAV, FTP)

### Picture

- HDR10 and HLG fitted to normal screens, or sent as HDR to an HDR screen (Linux with Wayland)
- Sharpen, denoise, deband, deinterlace, deblock, levels, crop, rotate, mirror, zoom and more
- Save a frame, every frame, a contact sheet, a section as MP4 or animation, or a recording

### Sound

- 10-band equalizer with presets, loudness, night mode, pitch, voice removal, crossfeed, echo
- Track, device and speaker choice, delay, external sound files, a second output, pass-through

### Subtitles

- Full control of style, size, position and timing, and a second subtitle at the same time
- Built-in editor: search lines, fix drift, merge files
- Online search, translation, and subtitles from speech with `whisper.cpp`

### Interface

| Full screen, with controls that slide in | Settings with search |
|:-:|:-:|
| <img src="docs/images/fullscreen.webp" alt="Full screen playback with the controls and a seek thumbnail"> | <img src="docs/images/settings.webp" alt="The VR and 3D page of the settings"> |

- Labels at the bottom left show how the file is decoded and what it holds. Click `H/W` to switch
  between graphics card and processor, or the sound label for the next track
- Every key and mouse action can be changed
- Six color themes, accent colors, compact mode, always on top, opacity, profiles
- Media keys and desktop controls
- English, Turkish, German and Spanish. A translation is one text file

[docs/FEATURES.md](docs/FEATURES.md) lists every feature and how it was tested. Some parts have not met
their real device yet, such as headsets, shutter glasses and receivers.

## Keys

| Key | Does | Key | Does |
|---|---|---|---|
| `Space` | Play or pause | `Enter` | Full screen |
| `Left` `Right` | Skip, further with `Ctrl` or `Shift` | `F3` | Open files |
| `Up` `Down` `M` | Volume, mute | `F5` | Preferences |
| `D` `F` | One frame back, forward | `F6` | Playlist |
| `X` `C` `Z` | Slower, faster, normal speed | `F7` | Quick adjust |
| `A` `L` | Next sound track, subtitle | `Tab` | File information |
| `V` `Shift+V` | Next VR picture, VR view | `J` `Shift+J` | Next 3D source, 3D output |
| `[` `]` `Home` | View angle, look ahead | `Ctrl+Shift+V` | Show in the VR headset |
| `Menu` | Right-click menu | `F1` | Version and license |

The right-click menu holds everything else.

## Build

```sh
git clone https://github.com/Sir-MmD/topplayer && cd topplayer
cargo build --release -p topplayer
```

This needs Rust, libmpv, ffmpeg, curl and OpenGL 3.3. [docs/BUILDING.md](docs/BUILDING.md) explains
the single files for each system, the tests and the optional programs.

## License

[GPL-3.0-only](LICENSE). Includes the Barlow font (SIL Open Font License) and the
[edge264](https://github.com/tvlabs/edge264) decoder (BSD 3-Clause). The licenses of all libraries
inside the downloads are in the `licenses.txt` files beside them.

The screenshots show *Sicario* (2015), which belongs to its rights holders and is not part of this
project, and panoramas from [Poly Haven](https://polyhaven.com) (CC0). The platform icons come from
[Simple Icons](https://simpleicons.org). All product names and logos belong to their owners.
TopPlayer is not connected to PotPlayer or Kakao.
