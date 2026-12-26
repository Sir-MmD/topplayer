# Feature checklist

The goal is every PotPlayer feature that makes sense on Linux. `[x]` means built and tested.

## VR and 3D (first priority)
- [x] Projections: 360, 180, fisheye (any lens angle), cubemap, equi-angular cubemap (EAC)
- [x] Source layouts: mono, side by side, top and bottom, swapped eyes, mirrored eyes
- [x] Outputs: one eye, side by side, top and bottom, row, column and checkerboard interleave
- [x] Anaglyph: red/cyan, green/magenta, yellow/blue (gray, half color, color, Dubois), red/blue, red/green
- [x] Views: normal, little planet, four cameras; look around, zoom, roll; wrap 180 to 360
- [x] Format detection from file names
- [ ] Format detection from file metadata
- [ ] Mouse, keyboard and gamepad look-around in the player
- [ ] Depth tuning (move the right image) and full-resolution frames
- [ ] Stereo subtitles with depth, position and auto mode
- [ ] Frame-sequential output for shutter glasses (engine done, display timing not)
- [ ] MVC (3D Blu-ray) decoding: needs a decoder, FFmpeg only decodes the base view
- [ ] Headset output through OpenXR

## Playback
- [ ] Files, folders, links, discs (DVD, Blu-ray), capture devices, TV (DVB), network folders
- [ ] Play, seek, frame step, configurable skips, speed with pitch control, A-B repeat, gapless
- [ ] Chapters, bookmarks, resume, seek thumbnails, repeat and shuffle modes
- [ ] Actions when playback ends, sleep timer, prevent screen lock

## Video
- [ ] Hardware decoding choice, HDR handling, ICC profiles, deinterlacing, frame doubling
- [ ] Brightness, contrast, saturation, hue, levels, sharpen, soften, denoise, deblock, deband
- [ ] Rotate, flip, crop, extend, pan, zoom, aspect ratio, margins, resize rules
- [ ] Shader stacks before and after scaling, VapourSynth scripts
- [ ] Save frame, burst capture, contact sheet, video recording

## Audio
- [ ] Track and device choice, second device, pass-through, channel mapping, resampling
- [ ] 10-band equalizer with presets, normalizer, effects, pitch, delay, recording, visualizer

## Subtitles
- [ ] All common formats, two at once, styling, position, delay, encoding, merge
- [ ] Browser and editor, save with new timing, online search, translation, speech to text

## Interface
- [ ] Player window, docked playlist, right-click menu, quick adjust, preferences
- [ ] Multiple playlists with search and sort, favorites, history, profiles
- [ ] Remappable keys, mouse, touch, gamepad and media keys; themes, opacity, languages
- [ ] Window sizes, full-screen modes, on-screen controls, playback information, command line

## Not planned
- DirectShow filters, Windows renderers, WMP visualizers, NVIDIA 3D Vision: Windows only
- Kakao account login, live broadcasting and chat: tied to a closed service
