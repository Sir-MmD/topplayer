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
- [~] Files, folders, links
- [ ] Discs (DVD, Blu-ray), capture devices, TV (DVB), network folders
- [~] Play, seek, frame step, speed, A-B repeat
- [ ] Configurable skips, pitch control, gapless
- [~] Chapters
- [ ] Bookmarks, resume, seek thumbnails, repeat and shuffle modes
- [ ] Actions when playback ends, sleep timer, prevent screen lock

## Video
- [ ] Hardware decoding choice, HDR handling, ICC profiles, deinterlacing, frame doubling
- [~] Brightness, contrast, saturation, hue, gamma, aspect ratio, save frame
- [ ] Levels, sharpen, soften, denoise, deblock, deband
- [ ] Rotate, flip, crop, extend, pan, zoom, margins, resize rules
- [ ] Shader stacks before and after scaling, VapourSynth scripts
- [ ] Burst capture, contact sheet, video recording

## Audio
- [ ] Device choice, second device, pass-through, channel mapping, resampling
- [~] 10-band equalizer, track choice, delay
- [ ] Equalizer presets, normalizer, effects, pitch, recording, visualizer

## Subtitles
- [~] Track choice, load a file, size, position, delay
- [ ] Two at once, styling, encoding, merge
- [ ] Browser and editor, save with new timing, online search, translation, speech to text

## Interface
- [x] Player window, docked playlist, right-click menu, quick adjust
- [ ] Preferences window
- [ ] Multiple playlists with search and sort, favorites, history, profiles
- [ ] Remappable keys, mouse, touch, gamepad and media keys; themes, opacity, languages
- [ ] Window sizes, full-screen modes, on-screen controls, playback information, command line

## Not planned
- DirectShow filters, Windows renderers, WMP visualizers, NVIDIA 3D Vision: Windows only
- Kakao account login, live broadcasting and chat: tied to a closed service
