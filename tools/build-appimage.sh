#!/usr/bin/env bash
# Run on the native Linux runner for the selected architecture.
set -euo pipefail
arch=${1:?expected architecture}
bin=${2:?expected launcher binary}
output=${3:?expected output AppImage}

# SHA-256 of the upstream release assets, before configuring the runtime.
case "$arch" in
    x86_64)
        tool_sha=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
        runtime_sha=95fcae18298788ee08e8fc29c4e33ac85dcd2b01fb631dda33d60b8ab8e5b4a5
        ;;
    aarch64)
        tool_sha=f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158
        runtime_sha=48dbb5d7ff4bdfdbfbfaf675e6ab21fa6646df693915c066a7443576967045e1
        ;;
    *) echo "Unsupported architecture: $arch" >&2; exit 1 ;;
esac
[[ $(uname -m) == "$arch" ]] || { echo "Expected a native $arch runner" >&2; exit 1; }

tmp=$(mktemp -d)
trap 'rm -r -- "$tmp"' EXIT
fetch() {
    curl -fsSL --retry 3 -o "$1" "$2"
    printf '%s  %s\n' "$3" "$1" | sha256sum --check
}

tool="$tmp/appimagetool"
runtime="$tmp/runtime"
fetch "$tool" "https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-$arch.AppImage" "$tool_sha"
fetch "$runtime" "https://github.com/VHSgunzo/uruntime/releases/download/v0.8.5/uruntime-appimage-squashfs-lite-$arch" "$runtime_sha"

# Set uruntime's fixed-width ELF policy on the distributed image itself.
# Mode 1 extracts on every launch, even without a terminal or FUSE access.
LC_ALL=C sed -i 's/URUNTIME_EXTRACT=3/URUNTIME_EXTRACT=1/' "$runtime"
grep -aq 'URUNTIME_EXTRACT=1' "$runtime"

appdir="$tmp/OpenCraftLauncher.AppDir"
install -Dm755 "$bin" "$appdir/usr/bin/opencraft-launcher"
install -Dm644 assets/linux/opencraft-launcher.desktop "$appdir/opencraft-launcher.desktop"
install -Dm644 assets/icon.png "$appdir/opencraft-launcher.png"
install -Dm644 assets/icon.png "$appdir/usr/share/icons/hicolor/256x256/apps/opencraft-launcher.png"
install -Dm644 assets/linux/LICENSE-uruntime "$appdir/usr/share/doc/opencraft-launcher/LICENSE-uruntime"
cat > "$appdir/AppRun" <<'RUN'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "$HERE/usr/bin/opencraft-launcher" "$@"
RUN
chmod +x "$appdir/AppRun" "$tool"
ARCH="$arch" "$tool" --appimage-extract-and-run --runtime-file "$runtime" "$appdir" "$output"
