#!/bin/sh
# Install apk-thumbnailer for the current user.
#
# The thumbnailer must live under /usr because Nautilus runs it inside a
# bubblewrap sandbox that only exposes /usr, /proc, /dev and /tmp.
set -eu

usage() {
    cat <<'EOF'
Usage: ./install.sh [--no-gui]

Builds the Rust binaries and installs:
  /usr/local/bin/apk-thumbnailer
  /usr/local/bin/apk-thumbnailer-settings  (unless --no-gui)
plus the thumbnailer and MIME files under $XDG_DATA_HOME
(~/.local/share by default). With the settings app, the desktop,
metainfo and icon files are installed too.
EOF
}

with_gui=1
for argument in "$@"; do
    case "$argument" in
        --no-gui) with_gui=0 ;;
        -h|--help) usage; exit 0 ;;
        *) echo "Unknown option: $argument" >&2; usage >&2; exit 2 ;;
    esac
done

if [ "$(id -u)" -eq 0 ]; then
    echo "Run this script as your normal user; it calls sudo only to install binaries." >&2
    exit 1
fi

if ! command -v cargo >/dev/null 2>&1; then
    echo "cargo is required. Install Rust from https://rustup.rs" >&2
    exit 1
fi

aapt2=$(command -v aapt2 2>/dev/null || true)
case "$aapt2" in
    /usr/*) ;;
    *)
        echo "aapt2 must be installed under /usr (found: ${aapt2:-nothing})." >&2
        echo "Nautilus cannot see tools installed in \$HOME." >&2
        echo "Install it, e.g.: sudo apt install aapt" >&2
        exit 1
        ;;
esac

if [ "$with_gui" -eq 1 ]; then
    if ! pkg-config --exists gtk4 libadwaita-1 2>/dev/null; then
        echo "GTK4 and libadwaita development files are required for the settings app." >&2
        echo "Install them (sudo apt install libgtk-4-dev libadwaita-1-dev)" >&2
        echo "or run ./install.sh --no-gui" >&2
        exit 1
    fi
fi

src_dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
data_dir=${XDG_DATA_HOME:-$HOME/.local/share}
cache_dir=${XDG_CACHE_HOME:-$HOME/.cache}

cd "$src_dir"
cargo build --locked --release -p apk-thumbnailer
if [ "$with_gui" -eq 1 ]; then
    cargo build --locked --release -p apk-thumbnailer-settings
fi

sudo install -Dm755 target/release/apk-thumbnailer /usr/local/bin/apk-thumbnailer
if [ "$with_gui" -eq 1 ]; then
    sudo install -Dm755 target/release/apk-thumbnailer-settings \
        /usr/local/bin/apk-thumbnailer-settings
fi

install -Dm644 data/apk.thumbnailer "$data_dir/thumbnailers/apk.thumbnailer"
install -Dm644 data/apk-bundles.xml "$data_dir/mime/packages/apk-bundles.xml"

if [ "$with_gui" -eq 1 ]; then
    install -Dm644 data/io.github.tangoman75.ApkThumbnailer.desktop \
        "$data_dir/applications/io.github.tangoman75.ApkThumbnailer.desktop"
    install -Dm644 data/io.github.tangoman75.ApkThumbnailer.metainfo.xml \
        "$data_dir/metainfo/io.github.tangoman75.ApkThumbnailer.metainfo.xml"

    for size in 16 24 32 48 64 128 256 512; do
        install -Dm644 \
            "data/icons/hicolor/${size}x${size}/apps/io.github.tangoman75.ApkThumbnailer.png" \
            "$data_dir/icons/hicolor/${size}x${size}/apps/io.github.tangoman75.ApkThumbnailer.png"
    done
    install -Dm644 data/icons/hicolor/scalable/apps/io.github.tangoman75.ApkThumbnailer.svg \
        "$data_dir/icons/hicolor/scalable/apps/io.github.tangoman75.ApkThumbnailer.svg"
fi

if command -v update-mime-database >/dev/null 2>&1; then
    update-mime-database "$data_dir/mime"
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f -t "$data_dir/icons/hicolor" >/dev/null 2>&1 || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$data_dir/applications" >/dev/null 2>&1 || true
fi

# Stale 1x1 failed-thumbnail markers block regeneration.
rm -rf "$cache_dir/thumbnails/fail/gnome-thumbnail-factory"

nautilus -q >/dev/null 2>&1 || true

echo "apk-thumbnailer installed."
if [ "$with_gui" -eq 1 ]; then
    echo "Open the settings app from your application grid: APK Thumbnailer."
fi
echo "Open a folder containing .apk/.xapk/.apks/.apkm files (or press Ctrl+R)."
