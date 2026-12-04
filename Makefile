CARGO ?= cargo
PREFIX ?= /usr/local
DATA_DIR ?= $(HOME)/.local/share

.PHONY: all build build-gui test lint fmt check install uninstall clean icon

all: build

build:
	$(CARGO) build --locked --release -p apk-thumbnailer

build-gui:
	$(CARGO) build --locked --release -p apk-thumbnailer-settings

test:
	$(CARGO) test -p apk-thumbnailer-core -p apk-thumbnailer

lint:
	$(CARGO) fmt --all -- --check
	$(CARGO) clippy -p apk-thumbnailer-core -p apk-thumbnailer --all-targets -- -D warnings

fmt:
	$(CARGO) fmt --all

check:
	$(CARGO) check -p apk-thumbnailer-core -p apk-thumbnailer

install:
	./install.sh

uninstall:
	./uninstall.sh

clean:
	$(CARGO) clean

# Re-render the hicolor PNGs from the scalable source icon.
icon:
	@for size in 16 24 32 48 64 128 256 512; do \
		mkdir -p data/icons/hicolor/$${size}x$${size}/apps; \
		resvg -w $$size -h $$size \
			data/icons/hicolor/scalable/apps/io.github.tangoman75.ApkThumbnailer.svg \
			data/icons/hicolor/$${size}x$${size}/apps/io.github.tangoman75.ApkThumbnailer.png; \
	done
