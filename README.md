# PicViewer

[English](README.md) | [简体中文](README.zh-CN.md)

A cross-platform image viewer written in Rust. Open one picture and PicViewer loads the other images in the same folder into a filmstrip along the bottom. Click a thumbnail, or step to the previous or next image.

Without a path, `picviewer` opens an empty window. Use Choose Image, press `⌘O` / `Ctrl+O`, or pass an image path on the command line. The interface follows the system language: Simplified Chinese, Traditional Chinese, English, or Japanese.

## Features

- Open common image formats and fit them to the window
- Scan sibling images in the same folder and show them as thumbnails
- Click a thumbnail, or use Previous / Next
- Keyboard: arrow keys or Space to move, Esc to quit
- Pass an image path on the command line, or open a file from the window
- Interface language follows the system: Simplified Chinese, Traditional Chinese, English, or Japanese
- Title bar shows the file name, pixel size, file size, and format
- Transparent images sit on a checkerboard

## Formats

JPEG, PNG, GIF (first frame), WebP, BMP, TIFF, ICO, TGA, QOI, PNM, HDR, OpenEXR, DDS, Farbfeld, and AVIF.

## Requirements

- [Rust](https://rustup.rs) stable with the 2024 edition (1.95 or newer)

On Linux, the interface also needs the usual windowing libraries. On Debian or Ubuntu:

```bash
sudo apt-get install build-essential pkg-config \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libwayland-dev \
  libgl1-mesa-dev libx11-dev
```

## Build and run

```bash
cargo run
cargo run -- /path/to/photo.jpg
```

On macOS and Linux, `./restart.sh` rebuilds and starts the app. It stops a previous build of this repository first, so the binary can be replaced.

```bash
./restart.sh                         # debug build
./restart.sh --release               # release build
./restart.sh -- /path/to/photo.jpg   # remaining arguments are passed to the program
```

## Command line

The first argument is an image path. PicViewer then lists the other supported images in that folder.

```bash
picviewer
picviewer /path/to/photo.jpg
```

## Keyboard

| Key | Action |
| --- | --- |
| `←` / `↑` | Previous image |
| `→` / `↓` / `Space` | Next image |
| `⌘O` / `Ctrl+O` | Open an image |
| `Esc` | Quit |

## Packages

Packaging scripts live in the repository. They are not required to build from source.

| Script | Output |
| --- | --- |
| `./package-mac.sh` | `dist/PicViewer.app` and a zip, on macOS |
| `./package-deb.sh` | `dist/picviewer_<version>_amd64.deb`. On Linux x86_64 it builds locally; elsewhere it builds `linux/amd64` with Docker |

Installing the package registers PicViewer as a handler for every format it can open: JPEG, PNG, GIF, WebP, BMP, TIFF, ICO, TGA, QOI, PNM, HDR, OpenEXR, DDS, Farbfeld, and AVIF. On Ubuntu, `sudo apt install ./dist/picviewer_<version>_amd64.deb` refreshes the desktop and MIME databases. On macOS, copy `PicViewer.app` to Applications and open it once; the app then appears in Finder’s Open With menu. Preview stays the default viewer unless you change it.

On macOS, a copy downloaded from the browser is quarantined. If the system says the app is damaged or cannot be opened, clear that attribute and open it again:

```bash
xattr -dr com.apple.quarantine /Applications/PicViewer.app
```

If `PicViewer.app` is not in Applications, use its actual path.

There is no Windows installer script. Build with `cargo build --release` and run `target/release/picviewer`.

## Development

```bash
cargo test
cargo build --release
```

## License

[MIT](LICENSE). You may use, modify, and distribute this software, including in commercial products, as long as the copyright notice and license text stay with the copies.
