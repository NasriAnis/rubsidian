#!/bin/sh
# Installs Rubsidian for the current user: the program, its icon and a menu entry.
set -e
cd "$(dirname "$0")"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
bin="$HOME/.local/bin"
# In a release the files sit next to this script; in the source tree they do not.
program=rubsidian; logo=rubsidian.png
[ -f "$program" ] || { program=target/release/rubsidian; logo=assets/logo/rubsidian.png; }
[ -f "$program" ] || { echo "Build it first: cargo build --release" >&2; exit 1; }
install -Dm755 "$program" "$bin/rubsidian"
install -Dm644 "$logo" "$data/icons/hicolor/512x512/apps/rubsidian.png"
mkdir -p "$data/applications"
sed "s|^Exec=.*|Exec=\"$bin/rubsidian\"|" rubsidian.desktop > "$data/applications/rubsidian.desktop"
echo "Installed. Rubsidian is in your application menu."
