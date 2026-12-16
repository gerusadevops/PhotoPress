<p align="center">
  <img src="assets/icon.png" alt="PhotoPress icon" width="128" />
</p>

<h1 align="center">PhotoPress</h1>

<p align="center">
  <strong>Compress and watermark batches of JPEG photos on your desktop — fast, private, and without uploading anything to the internet.</strong>
</p>

<p align="center">
  <strong>100% free and open source</strong> · No accounts, no ads, and no hidden limits.
</p>

## What is PhotoPress?

PhotoPress is a native, lightweight, cross-platform desktop application, **free and open source**, for preparing JPEG photographs before publishing or sharing them. It lets you combine two stages in a single pass —**compression/resizing** and **watermarking**— with real-time preview, parallel batch processing, and full control over the output folder and metadata.

All processing happens locally: your photos never leave your device.

## Motivation

I'm a photographer and I created PhotoPress because I wanted a tool that worked the way I wish this kind of application worked: simple, fast, private, and without complications or subscriptions. I'm building it with my own photography workflow in mind, and I hope it's useful to other photographers too.

## Key features

### 📦 Compression and resizing

- Choose the output **format** (**JPEG**, **HEIF/HEIC**, or **PNG**) and quality with an estimated size preview per file (PNG is lossless).
- Limit the **longest side** of images (never upscales small images).
- High-quality resizing with a Lanczos filter.
- Compression is applied before the watermark, so watermark pixel sizes refer to the final image.

### 🖋️ Watermark

- Watermark images in **PNG, JPG/JPEG, WebP, and BMP** format.
- **Watermark library**: save your usual logos or signatures and reuse them with one click.
- Option to convert a **white background to transparent** (ideal for JPG logos).
- **Position**: corners, centered edges, center, or **tiled**.
- **Size** relative to the photo width (percentage) or in fixed pixels.
- **Opacity** control and automatic proportional margins.
- If only the watermark is enabled, lossy formats are saved at maximum quality (PNG is always lossless).

### 👁️ Preview

- Real-time preview of the result as you change settings.
- Resizable divider between the options panel and the preview, which remembers its last width.
- Zoom up to 4× with trackpad pinch or Ctrl/Cmd + scroll, anchored under the pointer; pan by dragging or with two-finger trackpad scrolling, and press Space to reset.
- Navigate between photos in the folder with a thumbnail strip.
- A **temporal ruler** above the thumbnails marks days, subfolder changes, and photo bursts (a burst ends after a 10-minute gap, a day change, or a subfolder change), with dates in their own lane above the time chips. Up to three upcoming bursts sit side by side at the right edge and three previous bursts at the left edge, ordered from nearest to farthest; when a new burst replaces the oldest, the stack animates the slide-in and push-out. Clicking any marker jumps to its first photo.
- **Procedure pipeline**: procedures are grouped into **Selection** (Filter favorites), **Image processing** (Compression, Watermark) and **Export Type** (Export processed images, Clone in subdirectory, Move to subdirectory). Compression and Watermark are present by default, and procedures can be added back from **Add process**. Procedures with settings can be collapsed into a compact summary by clicking their header, and their collapsed state is remembered between sessions.
- **Export Type slot**: exactly one export type occupies the slot and each has its own output settings. **Export processed images** is selected by default; **Clone in subdirectory** copies originals byte for byte and **Move to subdirectory** moves them. Clone/Move preserve metadata, support custom file naming, and are mutually exclusive with image processing.
- **Favorites**: mark photos with `M` or the thumbnail marker. **Filter favorites** appears automatically in the pipeline when marking a favorite, exports only favorite photos, updates the batch statistics, and dims non-favorite photos in the preview.
- Estimated final size and total savings before exporting.

### 📁 Configurable output

- Customizable **output subfolder** (always inside the source folder).
- Processes **subfolders recursively** while preserving the directory structure.
- File names: **same**, `_wm` suffix, or `wm_` prefix.
- **Metadata** handling: keep EXIF and ICC (applying and cleaning orientation), apply orientation only, or ignore EXIF entirely.
- Option to **overwrite** or skip existing files.
- Automatically ignores hidden files and macOS resources (`._*`), and never reprocesses the output folder.

### ⚡ Performance and control

- **GPU acceleration** using `wgpu` compute shaders: Metal on macOS, Vulkan/DirectX 12 on Windows, and Vulkan on Linux. It accelerates JPEG encoding and Lanczos resizing (plus tiled watermark compositing on large images), automatically choosing the CPU path for small images or stages where GPU synchronization would be slower.
- Automatic **CPU fallback** when no compatible GPU or driver is available; no extra native dependencies are required. Set `PHOTOPRESS_DISABLE_GPU=1` to force CPU processing.
- The final report shows the GPU adapter/backend used or whether CPU fallback was active.
- **Parallel** processing using all CPU cores.
- Progress bar, current file, and the ability to **cancel** at any time.
- Final report with processed files, skipped files, detailed errors, elapsed time, and size reduction.
- Per-file errors are reported without stopping the rest of the batch.

### 🖥️ Desktop integration

- Adds **"Open with PhotoPress"** to the folder context menu:
  - **macOS**: creates `PhotoPress.app` in `~/Applications` and a Finder Quick Action (`~/Library/Services/Open with PhotoPress.workflow`), visible under right-click → **Quick Actions**.
  - **Windows**: registry entry for folders (direct right-click).
  - **Linux**: Nautilus script, KDE service, and `.desktop` entry.
- Opens a folder directly from the command line.
- Automatically remembers the last folder, options, selected watermark, and window size.

## Supported formats

| Type | Formats |
| --- | --- |
| Input (photos) | JPG, JPEG |
| Watermark | PNG, JPG, JPEG, WebP, BMP |
| Output | JPEG, HEIF (`.heic`), PNG |

## Requirements

- Stable [Rust](https://www.rust-lang.org/) (the project uses *edition 2024*).
- HEIF export uses the native ImageIO framework on **macOS** and
  [libheif](https://github.com/strukturag/libheif) on **Windows** and **Linux**
  (with an HEVC encoder such as x265).
- GPU acceleration requires a working Metal (macOS), DirectX 12/Vulkan (Windows),
  or Vulkan (Linux) driver. When unavailable, PhotoPress automatically uses the
  CPU path.
- On **Linux**, the libraries needed to build graphical interfaces and HEIF support:

```bash
sudo apt-get install -y \
  libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev \
  libxrandr-dev libxi-dev libxcb-render0-dev libxcb-shape0-dev \
  libxcb-xfixes0-dev pkg-config libheif-dev libheif-plugin-x265
```

- On **Windows**, install libheif with an HEVC encoder using
  [vcpkg](https://vcpkg.io/) (for example `cargo vcpkg -v build` with
  `cargo-vcpkg`).

## Installation and building

### Download a release

Prebuilt binaries for macOS, Windows and Linux are published on the
[Releases](https://github.com/gerusadevops/PixelManager/releases) page.
Download the archive for your platform and extract `PhotoPress` (`PhotoPress.exe`
on Windows).

> The macOS binary is ad-hoc signed but not notarized, so Gatekeeper may ask for
> confirmation the first time you open it (right-click → **Open**, or remove the
> quarantine attribute with `xattr -d com.apple.quarantine PhotoPress`).
> On Linux, install the runtime libraries listed in **Requirements** above.

### Build from source

Clone the repository and build in release mode:

```bash
git clone https://github.com/gerusadevops/PixelManager.git
cd PixelManager
cargo build --release --locked
```

The executable will be at `target/release/PhotoPress` (`PhotoPress.exe` on Windows).

You can also run it directly in development:

```bash
cargo run --release
```

### Publishing a release

Continuous integration builds and tests for **macOS, Windows, and Linux** on
every change. To publish a release, bump the version in `Cargo.toml`, commit,
then create and push a version tag:

```bash
git tag v0.1.0
git push origin v0.1.0
```

The `release` workflow tests, builds, packages and attaches the binaries to a
new GitHub Release automatically.

## Usage

1. **Choose a folder** with JPEG photos or open it from the command line:

   ```bash
   PhotoPress /path/to/my/photos
   ```

2. Enable **Compression** and/or **Watermark** and adjust the options to your liking.
3. Review the result and estimated size in the **preview**.
4. Configure the output folder, file name, and metadata handling.
5. Click **Export Now**. You can follow the progress and cancel at any time; when finished, you'll see a summary with the result and any errors.

### Folder context menu integration

```bash
# Add "Open with PhotoPress" to the folder context menu
PhotoPress --install-context-menu

# Remove it again
PhotoPress --uninstall-context-menu
```

On **macOS**, Finder doesn't show "Open with" for folders, so the entry is installed as an Automator Quick Action and appears under **Quick Actions** in the right-click menu (it also works when right-clicking a photo: it opens the folder containing it). If it doesn't show up immediately, restart Finder (Option + right-click its Dock icon → Relaunch) or quit and reopen it. If it's still hidden, enable it in System Settings → Privacy & Security → Extensions → Finder. After rebuilding the app, run `--install-context-menu` again to update the copy of `PhotoPress.app`.

## Project structure

```text
├── src/
│   ├── main.rs              # CLI entry point
│   ├── lib.rs               # Library entry point (shared by binary and tests)
│   ├── domain/              # Pure data model, no UI or I/O
│   │   ├── brand.rs         # Application name and identifiers
│   │   ├── options/         # Compression, watermark, and output options
│   │   └── plan.rs          # Jobs, render plan, preview sizing
│   ├── imaging/             # Reusable image pipeline
│   │   ├── decode.rs        # JPEG decoding and EXIF orientation
│   │   ├── transform.rs     # Resizing
│   │   ├── watermark.rs     # Watermark compositing
│   │   ├── encode.rs        # JPEG, HEIF, and PNG encoding and metadata
│   │   ├── gpu/             # wgpu compute: JPEG DCT, resize, watermark overlay
│   │   ├── thumbs.rs        # Thumbnails
│   │   └── pipeline.rs      # Shared batch + preview rendering
│   ├── app/                 # Use cases and orchestration
│   │   ├── controller.rs    # Application boundary for the UI
│   │   ├── batch.rs         # Parallel batch worker and report
│   │   ├── preview.rs       # Preview loading/composition
│   │   ├── estimate.rs      # Size estimation
│   │   └── scan.rs          # Photo discovery and output paths
│   ├── infra/               # Side effects and platform integration
│   │   ├── platform/        # macOS, Windows, Linux context menu
│   │   ├── library.rs       # Watermark library
│   │   ├── settings.rs      # Versioned preferences persistence
│   │   └── fs.rs            # Filesystem helpers
│   └── ui/                  # egui presentation layer
│       ├── app.rs           # App composition root
│       ├── views/           # Feature panels (source, compression, …)
│       ├── state.rs         # UI state types
│       ├── workers.rs       # Generic background worker
│       ├── theme.rs         # Colors, fonts, styling
│       ├── widgets.rs       # Reusable UI helpers
│       ├── format.rs        # Human-readable formatting
│       └── icon.rs          # App/window icons
├── assets/                  # Icon and fonts (JetBrains Mono, Lucide icons)
└── .github/workflows/       # Cross-platform build and tests
```

## Development

```bash
# Run the tests
cargo test --locked

# Build in release mode
cargo build --release --locked
```

User settings are stored in the operating system's configuration directory, under `PhotoPress` (`settings.json`), and library watermarks are stored in the application's data directory.

## Technology

Built in **Rust** on top of [egui/eframe](https://github.com/emilk/egui), with [image](https://github.com/image-rs/image) for decoding and encoding, [wgpu](https://wgpu.rs/) for GPU compute and presentation, [Rayon](https://github.com/rayon-rs/rayon) for parallel processing, [rfd](https://github.com/PolyMeilex/rfd) for native dialogs, [img-parts](https://github.com/forensicmatt/img-parts) for JPEG metadata handling, native **ImageIO** via `objc2-image-io` for HEIF on macOS, and [libheif-rs](https://github.com/Cykooz/libheif-rs) for HEIF on other platforms.

The fonts and icons included in `assets/fonts` belong to their respective projects and retain their original licenses (see `assets/fonts/OFL.txt` and `assets/fonts/lucide-icons-LICENSE.txt`).
