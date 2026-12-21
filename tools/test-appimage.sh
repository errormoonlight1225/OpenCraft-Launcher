#!/usr/bin/env bash
# Exercise the shipped ELF entry point, including the new build's update helper.
set -euo pipefail
image=${1:?expected AppImage}
version=${2:?expected version}
unset APPIMAGE APPDIR APPIMAGE_EXTRACT_AND_RUN
grep -aq "URUNTIME_EXTRACT=1" "$image"
tmp=$(mktemp -d)
trap 'rm -r -- "$tmp"' EXIT
target="$tmp/启动器 Test.AppImage"
staged="$tmp/启动器 Test.update.AppImage"
install -m755 "$image" "$staged"
printf 'previous build' > "$target"
true &
pid=$!
wait "$pid"

# Reject a different file, even if it is a byte-for-byte copy of this build.
cp "$staged" "$tmp/other.AppImage"
status=0
"$staged" --apply-update "$pid" "$target" "$tmp/other.AppImage" 0 || status=$?
[[ $status == 2 ]]
[[ $(cat "$target") == 'previous build' ]]

"$staged" --apply-update "$pid" "$target" "$staged" 0
cmp "$target" "$image"
[[ $(cat "$target.old") == 'previous build' ]]
[[ $("$target" --version) == "$version" ]]
