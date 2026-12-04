![GitHub language](https://img.shields.io/github/languages/top/TangoMan75/apk-thumbnailer)
![GitHub license](https://img.shields.io/github/license/TangoMan75/apk-thumbnailer)
![GitHub commit activity](https://img.shields.io/github/commit-activity/m/TangoMan75/apk-thumbnailer)
[![CI status](https://github.com/TangoMan75/apk-thumbnailer/workflows/CI/badge.svg)](https://github.com/TangoMan75/apk-thumbnailer/actions/workflows/ci.yml)
![GitHub stars](https://img.shields.io/github/stars/TangoMan75/apk-thumbnailer)
![Visitors](https://api.visitorbadge.io/api/visitors?path=https%3A%2F%2Fgithub.com%2FTangoMan75%2Fapk-thumbnailer&labelColor=%23697689&countColor=%2337d67a&style=flat)

APK Thumbnailer
===

<img src="./data/icons/hicolor/scalable/apps/io.github.tangoman75.ApkThumbnailer.svg" width="128" alt="APK Thumbnailer icon" />

Android launcher icons as native GNOME Files thumbnails
-------------------------------------------------------

Show the real launcher icon of every Android package in GNOME Files instead of a generic archive icon. **APK Thumbnailer** reads standalone `.apk` files and `.xapk`, `.apks` and `.apkm` bundles, renders adaptive icons, vector drawables and layer lists, then writes the PNG Nautilus asks for. A small GTK4/libadwaita settings app configures it, and a Flatpak manifest is included.

🌐 Project
----------

- GitHub repository: [github.com/TangoMan75/apk-thumbnailer](https://github.com/TangoMan75/apk-thumbnailer)
- Releases: [github.com/TangoMan75/apk-thumbnailer/releases](https://github.com/TangoMan75/apk-thumbnailer/releases)
- github page: [tangoman75.github.io/apk-thumbnailer](https://tangoman75.github.io/apk-thumbnailer)

🚀 Features
-----------

### ⚡ Native icon rendering

1. **Adaptive icons:** background and foreground layers are resolved through `aapt2 dump resources` and composited the way Android draws them.
2. **Vector drawables:** paths, groups, transforms, clip paths and ARGB colours are converted to SVG and rasterised with the `resvg` crate.
3. **Layer lists and selectors:** `<bitmap>`, `<inset>`, `<selector>` and `<animated-vector>` references are followed and composited.
4. **Smart fallback:** raster icons are preferred when large enough, XML candidates are tried next, and the largest plausible square image under `res/` is used as a last resort.

### 📦 Android bundles

1. **XAPK, APKS and APKM:** bundles are opened as ZIP archives and the base APK is selected from `manifest.json`, `info.json` or the `splits/` layout.
2. **Temporary extraction:** the base APK is extracted to `/tmp`, processed like a standalone APK, and discarded afterwards.
3. **Bounded work:** base APKs larger than 512 MiB, or extractions that would leave less than 512 MiB free, are skipped.

### 🛡️ Safety and performance

1. **Bounded archive reads:** every member is size-checked; images are capped at 32 MiB, metadata at 2 MiB and image dimensions at 4096 px.
2. **External tool timeout:** `aapt2` runs with a 30-second timeout and a 64 MiB output buffer.
3. **No runtime interpreter:** ZIP handling, image decoding, SVG rasterisation and PNG output are linked into the binary. `aapt2` is the only external helper.

### 🎛️ Desktop integration

1. **Nautilus thumbnailer:** installs a `.thumbnailer` entry and MIME definitions for `.xapk`, `.apks` and `.apkm` files.
2. **GNOME settings app:** a GTK4/libadwaita window with instant apply, size limits, bundle handling, debug logging, cache clearing and a Nautilus restart button.
3. **Flatpak packaging:** the settings app and CLI can be built as a Flatpak; host thumbnail generation still uses the regular installer.
4. **One-command install:** built release binaries are installed to `/usr/local/bin` so the Nautilus sandbox can execute them.

📡 Command-line interface
-------------------------

`apk-thumbnailer` is the thumbnailer executable. Nautilus calls it as `apk-thumbnailer <input> <output.png> <size>`; it can also be run manually.

```text
apk-thumbnailer [OPTIONS] <INPUT> <OUTPUT> [SIZE]
```

1. **[INPUT]:** an `.apk`, `.xapk`, `.apks` or `.apkm` file.
2. **[OUTPUT]:** destination PNG file; parent directories are created.
3. **[SIZE]:** requested thumbnail size in pixels, clamped to 16–1024 (default `256`).

| Flag | Meaning |
|---|---|
| `--max-size PX` | Clamp the requested size |
| `--bundle-max-mib MIB` | Base-APK limit (default 512) |
| `--free-space-margin-mib MIB` | Free-space margin before extraction (default 512) |
| `--no-bundles` | Skip XAPK/APKS/APKM files |
| `--debug` | Print commands and diagnostics to stderr |
| `--config FILE` | Use an alternate config file |
| `--aapt2 FILE` | Use an alternate `aapt2` |

Command-line flags always override the config file. That matters because Nautilus runs thumbnailers in a bubblewrap sandbox that may not expose `$HOME`.

📦 Installation
---------------

1. **Install system dependencies:** `aapt2` (Ubuntu `aapt` package) must live under `/usr`, because the Nautilus sandbox only exposes `/usr`, `/proc`, `/dev` and `/tmp`. Install GTK4 and libadwaita development files if you want the settings app:

   ```sh
   sudo apt install aapt libgtk-4-dev libadwaita-1-dev
   ```

2. **Install Rust 1.82 or newer:** use [rustup](https://rustup.rs) or your distribution's `rustc` and `cargo`.

3. **Clone the repository:**

   ```sh
   git clone https://github.com/TangoMan75/apk-thumbnailer.git
   cd apk-thumbnailer
   ```

4. **Run the installer:**

   ```sh
   ./install.sh
   ```

   Use `./install.sh --no-gui` to skip the settings app and the GTK dependency. The installer builds release binaries, asks for your password once for `sudo install`, and writes:

   | File | Location |
   |---|---|
   | `apk-thumbnailer` | `/usr/local/bin/apk-thumbnailer` |
   | `apk-thumbnailer-settings` | `/usr/local/bin/apk-thumbnailer-settings` |
   | `apk.thumbnailer` | `~/.local/share/thumbnailers/apk.thumbnailer` |
   | `apk-bundles.xml` | `~/.local/share/mime/packages/apk-bundles.xml` |
   | settings desktop file | `~/.local/share/applications/` |
   | metainfo | `~/.local/share/metainfo/` |
   | icons | `~/.local/share/icons/hicolor/` |

5. **Reload Nautilus:** reopen the folder or press `Ctrl+R`. Thumbnails are generated asynchronously, about 3 seconds after a file's modification time.

You can also build manually:

```sh
cargo build --locked --release -p apk-thumbnailer
cargo build --locked --release -p apk-thumbnailer-settings
```

Or use `make build` and `make build-gui`.

🛠️ Usage
--------

1. **Configure the thumbnailer:** launch **APK Thumbnailer** from the application grid, or run:

   ```sh
   apk-thumbnailer-settings
   ```

   The window controls bundle thumbnailing, the maximum thumbnail size (16–1024 px), the maximum base-APK size, the required free space and debug logging. It also provides buttons to reset the settings, clear the failed-thumbnail cache and restart Nautilus.

2. **Browse your Android packages:** open a folder containing `.apk`, `.xapk`, `.apks` or `.apkm` files. Nautilus will show the launcher icon as the thumbnail.

3. **Generate a thumbnail manually:**

   ```sh
   apk-thumbnailer /path/to/app.apk /tmp/icon.png 256
   apk-thumbnailer --debug /path/to/app.xapk /tmp/icon.png 256
   apk-thumbnailer --no-bundles app.xapk /tmp/icon.png 512
   apk-thumbnailer --config ./config.toml app.apk /tmp/icon.png 256
   ```

4. **Edit the config file (optional):** settings are saved to `~/.config/apk-thumbnailer/config.toml`:

   ```toml
   bundles = true
   max_thumbnail_size = 1024
   bundle_max_mib = 512
   free_space_margin_mib = 512
   debug = false
   ```

   `APK_THUMBNAILER_DEBUG=1` enables debug output for a single run.

5. **Use the Flatpak build (optional):**

   ```sh
   flatpak-builder --user --install --force-clean build-dir \
     flatpak/io.github.tangoman75.ApkThumbnailer.yml
   flatpak run io.github.tangoman75.ApkThumbnailer
   ```

   Flatpak cannot register a thumbnailer that the host Nautilus sandbox can execute (known Flatpak limitation, issue #4923). The Flatpak ships the settings app and CLI; host thumbnail generation still requires `./install.sh`. Regenerate `flatpak/cargo-sources.json` whenever `Cargo.lock` changes:

   ```sh
   python3 flatpak-cargo-generator.py Cargo.lock -o flatpak/cargo-sources.json
   ```

🖇️ Dependencies / Requirements
------------------------------

**APK Thumbnailer** requires the following dependencies:

1. **`aapt2`:** provided by the Ubuntu `aapt` package and installed under `/usr`. It lists icon candidates and dumps binary XML and resources.
2. **Rust 1.82+:** `cargo` and `rustc` to build the workspace.
3. **GTK4 and libadwaita development files:** required only for the settings app (`libgtk-4-dev`, `libadwaita-1-dev`). Skip them with `./install.sh --no-gui`.
4. **`flatpak-builder`:** optional, only to build the Flatpak.
5. **Python 3 and `flatpak-cargo-generator.py`:** optional, only to refresh the pinned crate sources for Flatpak.

🐞 Troubleshoot
---------------

1. **No thumbnails at all:** check that `aapt2` is in `/usr/bin` and `/usr/local/bin/apk-thumbnailer` exists. Then remove `~/.cache/thumbnails/fail/gnome-thumbnail-factory/` and restart Nautilus with `nautilus -q`. The settings app has buttons for both actions.
2. **A specific file stays generic:** failed attempts are cached as 1×1 PNGs in `~/.cache/thumbnails/fail/gnome-thumbnail-factory/`. Clear the cache and retry; run the CLI manually with `--debug` to see the actual error.
3. **Bundle files have the wrong MIME type:** after installation, check with:

   ```sh
   gio info -a standard::content-type app.xapk
   ```

   It should report `application/x-xapk` (or the matching type for `.apks` / `.apkm`).
4. **Check the thumbnail cache:** cached thumbnails are named after the MD5 of the file URI, for example `~/.cache/thumbnails/large/<md5>.png`.
5. **The settings app is missing:** the installer skipped it because GTK4/libadwaita were unavailable. Install `libgtk-4-dev` and `libadwaita-1-dev`, then rerun `./install.sh`.
6. **Flatpak does not generate host thumbnails:** this is expected. Install with `./install.sh` on the host; the Flatpak settings app detects the situation and avoids writing a broken thumbnailer entry.

🧪 Testing Strategy
-------------------

1. **Unit and integration tests:** run `make test`, or directly:

   ```sh
   cargo test -p apk-thumbnailer-core -p apk-thumbnailer
   ```

   The tests build synthetic APK and bundle archives in temporary directories, so they need no network access and no sample APKs.

2. **Lint and formatting:** run `make lint`, or directly:

   ```sh
   cargo fmt --all -- --check
   cargo clippy -p apk-thumbnailer-core -p apk-thumbnailer --all-targets -- -D warnings
   ```

3. **Manual verification:** run the CLI against a real APK and bundle with `--debug`, then inspect the generated PNG.

   ```sh
   apk-thumbnailer --debug app.apk /tmp/icon.png 512
   ```

4. **Continuous integration:** GitHub Actions runs formatting, Clippy and tests for the core and CLI, builds the settings app in a separate GTK4/libadwaita job, and produces a Flatpak bundle.

🐛 Limitations
--------------

1. ⚠️ **Packages without icons:** system/config APKs with no launcher icon keep the generic file icon.
2. ⚠️ **Approximated vector features:** gradient fills use their start colour, and monochrome (themed) icon layers are ignored.
3. ⚠️ **Encrypted APKM files:** encrypted `.apkm` bundles cannot be read.
4. ⚠️ **Standalone APKs are not size-capped:** they are read in place and individual members are bounded. Only base APKs extracted from bundles are limited by the 512 MiB cap.
5. ⚠️ **Large bundles are skipped:** bundles whose base APK exceeds 512 MiB, or would leave less than 512 MiB free, produce no thumbnail.
6. ⚠️ **Flatpak limitation:** Flatpak cannot register a host-executable Nautilus thumbnailer; host installation is still required for thumbnails.
7. ⚠️ **GNOME Files focus:** the project targets Nautilus. Other file managers that implement the freedesktop thumbnailer spec may work but are untested.

📝 Notes
--------

- The thumbnailer binary must live under `/usr` (`/usr/local/bin` by default) because Nautilus runs thumbnailers inside a bubblewrap sandbox that only exposes `/usr`, `/proc`, `/dev` and `/tmp`.
- The settings app writes every option into the `Exec=` line of `~/.local/share/thumbnailers/apk.thumbnailer`. This is intentional: the sandbox may not expose `$HOME`, so the config file alone is not enough.
- Thumbnails are generated asynchronously, roughly 3 seconds after a file's modification time.
- The workspace is split into `crates/core` (parsing, rendering, bundles, config), `crates/cli` (`apk-thumbnailer`) and `crates/gui` (`apk-thumbnailer-settings`). Shared data files live under `data/`, and Flatpak packaging under `flatpak/`.

🤝 Contributing
---------------

Thank you for your interest in contributing to **APK Thumbnailer**.

Before opening a pull request, run `make lint` and `make test`. If you want to report a bug, please check first whether it was [reported already](https://github.com/TangoMan75/apk-thumbnailer/issues).

📜 License
----------

Copyrights (c) 2026 TangoMan75

[![License](https://img.shields.io/badge/Licence-MIT-green.svg)](LICENSE)
Distributed under the MIT license.

If you like **APK Thumbnailer** please star, follow or tweet:

[![GitHub stars](https://img.shields.io/github/stars/TangoMan75/apk-thumbnailer?style=social)](https://github.com/TangoMan75/apk-thumbnailer/stargazers)
[![GitHub followers](https://img.shields.io/github/followers/TangoMan75?style=social)](https://github.com/TangoMan75)
[![Twitter](https://img.shields.io/twitter/url?style=social&url=https%3A%2F%2Fgithub.com%2FTangoMan75%2Fapk-thumbnailer)](https://twitter.com/intent/tweet?text=Wow:&url=https%3A%2F%2Fgithub.com%2FTangoMan75%2Fapk-thumbnailer)

🙏 Acknowledgements
-------------------

- **Android `aapt2`:** lists icon resources and decodes binary XML and resource tables.
- **`resvg`:** rasterises the SVG produced from Android vector drawables.
- **GTK4 and libadwaita:** provide the native GNOME settings window.
- **`zip`, `image` and `clap`:** handle archives, image decoding and the command-line interface.

👋 Let's Build Your Next Project Together !
-------------------------------------------

Clean code. Clear communication.

From first sketch to final launch, I've got your back.

[![tangoman.io](https://img.shields.io/badge/✉️%20Get%20in%20touch%20now%20!-FD9400?style=for-the-badge)](https://tangoman.io)
