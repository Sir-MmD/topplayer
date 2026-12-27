# Feature checklist

`[x]` means built and tested,
`[~]` built, but tested only in part or not with the real device or service, `[ ]` not there.

## VR and 3D
- [x] Projections: 360, 180, fisheye (any lens angle), cubemap, equi-angular cubemap (EAC)
- [x] Source layouts: mono, side by side, top and bottom, swapped eyes, mirrored eyes
- [x] Spatial video (MV-HEVC) and 3D Blu-ray copies in MKV (MVC) with both eyes
- [x] Outputs: one eye, side by side, top and bottom, row, column and checkerboard interleave
- [x] Anaglyph: red/cyan, green/magenta, yellow/blue (gray, half color, color, Dubois), red/blue, red/green
- [x] Views: normal, little planet, four cameras; look around, zoom, roll; wrap 180 to 360
- [x] Format detection from file names and file metadata
- [x] Look around with mouse and keyboard, view angle by wheel, tilt, depth tuning
- [x] Text and styled subtitles, one per eye, with depth
- [~] VR headset through OpenXR: VR all around, flat and 3D films on a cinema screen, subtitles,
      also in laptops where the headset hangs on the second graphics chip. Tested with Monado's
      simulated headset. The software must offer `XR_KHR_opengl_enable` and `XR_MNDX_egl_enable`
- [~] Frame-sequential output for shutter glasses: redraws on every refresh, no glasses to test
- [~] Gamepad look-around: no gamepad to test
- [~] 3D Blu-ray files as MakeMKV writes them: tested with files of the same structure
- [ ] Picture subtitles (Blu-ray, DVD) inside VR projections
- [ ] 3D from a Blu-ray disc itself, where the second eye is in a separate stream

## Playback
- [x] Files, folders, resume, bookmarks, chapters, seek thumbnails of the exact frame, recent files, favorites
- [x] Speed, section repeat, adjustable skips, frame step, go to a time, shuffle, repeat modes
- [x] DVD with menus by key and mouse, DVD and Blu-ray titles and chapters from a folder
- [~] Blu-ray menus, discs in a drive, audio CD, webcam: no hardware tested
- [~] TV: recording at a set time tested, the channel file and a TV card not
- [~] Web video, needs yt-dlp
- [x] Network folders over HTTP; [~] WebDAV and FTP with local stand-ins only
- [~] Sleep, shut down, quit or close when the list ends; keep the screen on
- [ ] Recording the desktop

## Video
- [x] Decoder choice, scaling, deinterlace, deband, dither, HDR shown on a normal screen
- [x] Mirror, flip, rotate, trim, extend, sharpen, soften, denoise, deblock, levels, frame doubling
- [x] Zoom, move, picture shape, window sizes; [~] shader files, VapourSynth scripts
- [x] Save or copy a frame, every frame, contact sheet, recording
- [x] Save a section as it is, as MP4 or as an animation, and its sound
- [~] HDR films shown as HDR on Wayland (KDE and others with color management), also in VR and 3D.
      Tested with a simulated HDR screen, not yet looked at on a real one

## Audio
- [x] 10-band equalizer with presets, loudness, night mode, pitch, voice removal, crossfeed, echo
- [x] Track, device and speaker choice, delay, external sound files, second output, picture for music
- [~] Pass-through to a receiver: no receiver to test

## Subtitles
- [x] Style, size, color, outline, box, position, encoding and language settings
- [x] Track choice, a second track, delay, load a file, save or copy the text on screen
- [x] Browser and editor, new timing, drift correction, merge
- [x] Speech to text with whisper.cpp
- [~] Online search (OpenSubtitles) and translation (LibreTranslate, DeepL): tested with stand-ins

## Interface
- [x] Player window with format readout, playlist, right-click menu with lists that open under the pointer, quick adjust, preferences
- [x] Full screen with controls that slide in at the edges, compact mode, always on top, opacity
- [x] An icon of its own in the taskbar, also without a package (Wayland desktops with `xdg-toplevel-icon`); `--install` adds the single file to the app menu
- [x] An About page with the version, license and links to the project
- [x] Several playlists, sort, search, drag and drop, one window for all files
- [x] Media keys and desktop controls (MPRIS), remappable keys and mouse actions
- [x] Themes (the default one has the colors of the logo), accent colors, profiles; English, Turkish, German and Spanish

## Systems
- [x] Linux on x86-64, as a package or as one file
- [~] Linux on ARM64, as one file: tested in an emulator, not on a real machine
- [~] Windows on x86-64 and ARM64, as one file: x86-64 tested in Wine, not on real Windows, and there without online search, translation, network folders, hardware decoding and a headset; ARM64 only built. Without HDR output, audio CDs and TV cards
- [~] macOS 11 or newer on Apple and Intel processors, as an app: built, never started on a Mac. Without VR headset, HDR output, audio CDs and TV cards

## Not planned
- DirectShow filters, Windows renderers, WMP visualizers, NVIDIA 3D Vision: Windows only
- Kakao account login, live broadcasting and chat: tied to a closed service
