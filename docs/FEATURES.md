# Feature checklist

The goal is every PotPlayer feature that makes sense on Linux. `[x]` means built and tested,
`[~]` built but not yet tried by hand, `[ ]` still to do.

## VR and 3D (first priority)
- [x] Projections: 360, 180, fisheye (any lens angle), cubemap, equi-angular cubemap (EAC)
- [x] Source layouts: mono, side by side, top and bottom, swapped eyes, mirrored eyes
- [x] Outputs: one eye, side by side, top and bottom, row, column and checkerboard interleave
- [x] Anaglyph: red/cyan, green/magenta, yellow/blue (gray, half color, color, Dubois), red/blue, red/green
- [x] Views: normal, little planet, four cameras; look around, zoom, roll; wrap 180 to 360
- [x] Format detection from file names
- [ ] Format detection from file metadata
- [~] Mouse and keyboard look-around, view angle by wheel, tilt
- [ ] Gamepad look-around
- [~] Depth tuning (move the right image) and full-resolution frames
- [x] Stereo text subtitles: one per eye, with depth, placed by output mode
- [ ] Stereo image subtitles (Blu-ray, DVD) and styled ASS
- [ ] Frame-sequential output for shutter glasses (engine done, display timing not)
- [ ] MVC (3D Blu-ray) decoding: needs a decoder, FFmpeg only decodes the base view
- [ ] Headset output through OpenXR

## Playback
- [x] Files, folders, resume, bookmarks, chapters, seek thumbnails, recent files
- [x] Speed, A-B repeat, adjustable skips, frame step, go to a time
- [~] Links (web video needs yt-dlp), favorites, shuffle, repeat modes, gapless
- [~] DVD, Blu-ray, audio CD, webcam, digital TV: menu entries only, no hardware tested
- [~] Sleep, shut down, quit or close when the list ends; keep the screen on
- [ ] Disc menus, TV channel list and recording schedule, screen capture, FTP and WebDAV browser

## Video
- [x] Decoder choice, scaling, deinterlace, deband, dither, HDR tone mapping (settings accepted by mpv)
- [x] Mirror, flip, trim, extend, sharpen, soften, denoise, deblock, levels, frame doubling (each filter runs)
- [~] Rotate, zoom, move, picture shape, window sizes, shader files
- [x] Save a frame, contact sheet, recording
- [~] Save every frame
- [ ] HDR output to an HDR display, shader list with before and after scaling, VapourSynth scripts, copy a frame

## Audio
- [x] 10-band equalizer with presets, loudness, night mode, pitch, voice removal, crossfeed, echo and more
- [~] Track, device and speaker choice, pass-through, delay, external sound files
- [ ] Second output device, visualizer, sound-only recording

## Subtitles
- [x] Style, size, color, outline, box, position, encoding and language settings
- [~] Track choice, a second track at the same time, delay, load a file, save the text on screen
- [ ] Browser and editor, save with new timing, merge, online search, translation, speech to text

## Interface
- [x] Player window, playlist, right-click menu, quick adjust, preferences with search, information
- [x] Full screen with controls that slide in at the screen edges
- [~] Remappable keys, mouse actions, playlist search
- [ ] Several playlists, sort, drag and drop, media keys (MPRIS), gamepad, touch
- [ ] Themes, opacity, languages, profiles

## Not planned
- DirectShow filters, Windows renderers, WMP visualizers, NVIDIA 3D Vision: Windows only
- Kakao account login, live broadcasting and chat: tied to a closed service
