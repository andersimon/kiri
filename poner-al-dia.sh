#!/usr/bin/env bash
# Builds the release program and leaves it in kiri.exe; with `--features studio`, in kiri-studio.exe. One that is running
# cannot be written over, but it can be moved aside. It carries inside what another computer would have to install apart
# ("crt-static"), and no path of this one (Cargo.toml).
cd "$(dirname "$0")" || exit 1
export RUSTFLAGS="-C target-feature=+crt-static"

name=kiri
previous=
for arg in "$@"; do
  case "$previous $arg" in
    "--features "*studio* | "-F "*studio* | *" --features="*studio* | *" -F"*studio* | *" --all-features") name=kiri-studio ;;
  esac
  previous=$arg
done

./compilar.sh build --release "$@" || exit 1
aside() { mv -f "$1" "$2" 2>/dev/null; }
# If what is still open is the version from before that one, it is moved aside under another name.
if [ -f "$name.exe" ] && ! aside "$name.exe" "$name-previous.exe"; then
  { aside "$name-previous.exe" "$name-open.exe" && aside "$name.exe" "$name-previous.exe"; } || { echo "Close $name and try again."; exit 1; }
fi
cp "${CARGO_TARGET_DIR:-target}/release/kiri.exe" "$name.exe" && echo "Done: $name.exe"
