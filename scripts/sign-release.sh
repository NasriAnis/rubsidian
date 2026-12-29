#!/usr/bin/env bash
# Writes update.txt, the list that installed copies look at to find a new version, and its signature.
# Usage: sign-release.sh <version> <files>, with the private key in UPDATE_KEY.
set -euo pipefail
source="$(cd "$(dirname "$0")/.." && pwd)"
version="$1"; shift
built="$(sed -n 's/^version = "\(.*\)"/\1/p' "$source/Cargo.toml" | head -1)"
# Otherwise, updated copies would find the same update again and again.
[ "$version" = "$built" ] || { echo "The tag says $version, but Cargo.toml says $built" >&2; exit 1; }
public="$(tr -d '[:space:]' < "$source/assets/update.pub")"
if [ -z "$public" ]; then
  echo "::warning::There is no key in assets/update.pub, so this release has no updates. See scripts/update-key.sh"
  exit 0
fi
[ -n "${UPDATE_KEY:-}" ] || { echo "The secret UPDATE_KEY is missing. See scripts/update-key.sh" >&2; exit 1; }
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
(umask 077; printf '%s\n' "$UPDATE_KEY" > "$work/key.pem")
# The programs only accept what fits the key they were built with.
got="$(openssl pkey -in "$work/key.pem" -pubout -outform DER | tail -c 32 | od -An -tx1 | tr -d ' \n')"
[ "$got" = "$public" ] || { echo "UPDATE_KEY does not belong to assets/update.pub" >&2; exit 1; }
{ echo "version $version"; sha256sum "$@"; } > update.txt
openssl pkeyutl -sign -rawin -inkey "$work/key.pem" -in update.txt -out update.txt.sig
echo "Signed:"; cat update.txt
