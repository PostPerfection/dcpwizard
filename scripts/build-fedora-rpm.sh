#!/usr/bin/env bash

set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PLUGIN_BUILD="${1:-}"
FFMPEG_MPV_DIR="${2:-${FFMPEG_MPV_DIR:-}}"

if [[ -z "$PLUGIN_BUILD" || -z "$FFMPEG_MPV_DIR" ]]
then
    echo "usage: $0 /path/to/grok-gpu-plugin/build [/path/to/ffmpeg-mpv-linux-x86_64, default \$FFMPEG_MPV_DIR]" >&2
    exit 2
fi

if [[ ! -f "$PLUGIN_BUILD/libgpup.so" ]]; then
    echo "no libgpup.so in $PLUGIN_BUILD" >&2
    exit 1
fi

export PKG_CONFIG_PATH="$FFMPEG_MPV_DIR/lib/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
export LD_LIBRARY_PATH="$FFMPEG_MPV_DIR/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
# without it ffmpeg-sys-next can link the system FFmpeg
export FFMPEG_DIR="$FFMPEG_MPV_DIR"

cargo build --release -p dcpwizard-cli --manifest-path "$ROOT/rust/Cargo.toml"
"$ROOT/scripts/setup-tauri-bin.sh"
cp -L "$PLUGIN_BUILD/libgpup.so" "$ROOT/gui/src-tauri/libgpup.so"

CUDA_ARCH="$(cuobjdump --list-elf "$ROOT/gui/src-tauri/libgpup.so" | grep -oE 'sm_[0-9]+' | head -1)"
if [[ -z "$CUDA_ARCH" ]]; then
    echo "cuobjdump found no cubin in libgpup.so" >&2
    exit 1
fi
RPM_RELEASE="${RPM_RELEASE_NUMBER:-1}.${CUDA_ARCH/_/}"

FFMPEG_MPV_FILES="$("$ROOT/scripts/ffmpeg-mpv-bundle-config.sh" "$FFMPEG_MPV_DIR" Linux)"

cd "$ROOT/gui"
pnpm install --frozen-lockfile
# the plugin is private, the committed config leaves it out
PLUGIN_FILES='{"bundle":{"linux":{"rpm":{"release":"'"$RPM_RELEASE"'","files":{"/usr/lib/dcpwizard/libgpup.so":"libgpup.so"}}}}}'
pnpm tauri build --bundles rpm --config "$FFMPEG_MPV_FILES" --config "$PLUGIN_FILES"

# tauri names the file after the product name, which has a space
shopt -s nullglob
for rpm in "$ROOT"/gui/src-tauri/target/release/bundle/rpm/*\ *-"$RPM_RELEASE".*.rpm; do
    mv "$rpm" "${rpm// /-}"
    "$ROOT/scripts/check-linux-package-payload.sh" "${rpm// /-}"
    echo "wrote ${rpm// /-}"
done
