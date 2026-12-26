# TopPlayer

A video player for Linux with VR and 3D, written in Rust with Slint and libmpv.

Needs `mpv` (libmpv) and OpenGL 3.3. Build and run:

    cargo run --release -p topplayer -- file-or-folder

VR and 3D formats are picked up from file names such as `clip_180_LR.mp4` or `film.HSBS.mkv`,
or can be set from the right-click menu. In VR, drag to look around and use the wheel to change
the view angle. `V` steps through VR formats and `J` through 3D formats.

Run the tests with `cargo test`. The VR tests compare the GPU output with ffmpeg.
See [docs/FEATURES.md](docs/FEATURES.md) for what is done and what is left.

Licensed under GPL-3.0. The Barlow font is under the SIL Open Font License.
