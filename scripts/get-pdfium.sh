#!/usr/bin/env bash
# Fetches the PDFium library that shows PDF files into vendor/pdfium. Everything else builds without it.
# Name a system, like Darwin-arm64, to get the library for that one instead of this one.
# The build number has to match the `pdfium_…` version that the pdfium-render crate is made for.
set -euo pipefail
cd "$(dirname "$0")/.."
build=8179
case "${1:-$(uname -s)-$(uname -m)}" in
  Linux-x86_64) name=linux-x64 file=lib/libpdfium.so sum=b4766a6bf2856efbcc6c3cc7d6ae9022bdc6bb36ddc1acdd92d1f1873f773f4b ;;
  Darwin-arm64) name=mac-arm64 file=lib/libpdfium.dylib sum=44b7c6f55dd33454d0909728bd0adf6c86a8e141b36f07a6b6f50e228e1dfb46 ;;
  MINGW*-x86_64 | MSYS*-x86_64) name=win-x64 file=bin/pdfium.dll sum=836a77c9053f624839c66010cddea7b675628a36b8831d2330178bb169d241b6 ;;
  *) echo "There is no PDFium set up for this system in $0" >&2; exit 1 ;;
esac
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
curl -fsSL --retry 3 -o "$work/pdfium.tgz" \
  "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F$build/pdfium-$name.tgz"
if command -v sha256sum >/dev/null; then got="$(sha256sum "$work/pdfium.tgz")"; else got="$(shasum -a 256 "$work/pdfium.tgz")"; fi
[ "${got%% *}" = "$sum" ] || { echo "The download is not the expected file: ${got%% *}" >&2; exit 1; }
mkdir "$work/out"
tar xzf "$work/pdfium.tgz" -C "$work/out"
mkdir -p vendor/pdfium
cp "$work/out/$file" vendor/pdfium/
# Its own license and those of the libraries inside it.
{ cat "$work/out/LICENSE"; find "$work/out/licenses" -type f 2>/dev/null | sort | while read -r f; do printf '\n\n==== %s ====\n\n' "$(basename "$f")"; cat "$f"; done; } > vendor/pdfium/LICENSE
echo "PDFium $build is in vendor/pdfium"
