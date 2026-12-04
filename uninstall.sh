#!/bin/sh
# Remove apk-thumbnailer.
set -eu

if [ "$(id -u)" -eq 0 ]; then
    echo "Run this script as your normal user; it calls sudo only to remove binaries." >&2
    exit 1
fi

data_dir=${XDG_DATA_HOME:-$HOME/.local/share}
cache_dir=${XDG_CACHE_HOME:-$HOME/.cache}

sudo rm -f /usr/local/bin/apk-thumbnailer
sudo rm -f /usr/local/bin/apk-thumbnailer-settings

rm -f "$data_dir/thumbnailers/apk.thumbnailer"
rm -f "$data_dir/mime/packages/apk-bundles.xml"
rm -f "$data_dir/applications/io.github.tangoman75.ApkThumbnailer.desktop"
rm -f "$data_dir/metainfo/io.github.tangoman75.ApkThumbnailer.metainfo.xml"

for size in 16 24 32 48 64 128 256 512; do
    rm -f "$data_dir/icons/hicolor/${size}x${size}/apps/io.github.tangoman75.ApkThumbnailer.png"
done
rm -f "$data_dir/icons/hicolor/scalable/apps/io.github.tangoman75.ApkThumbnailer.svg"

if command -v update-mime-database >/dev/null 2>&1; then
    update-mime-database "$data_dir/mime"
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f -t "$data_dir/icons/hicolor" >/dev/null 2>&1 || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$data_dir/applications" >/dev/null 2>&1 || true
fi

rm -rf "$cache_dir/thumbnails/fail/gnome-thumbnail-factory"
nautilus -q >/dev/null 2>&1 || true

echo "apk-thumbnailer removed."
