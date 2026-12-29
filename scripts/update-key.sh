#!/usr/bin/env bash
# Once, by the owner of the repository: makes the key that releases are signed with, so that installed copies
# accept them as updates. The public half goes to assets/update.pub, to be committed. The private half goes to a
# file outside the repository and to GitHub, as the secret UPDATE_KEY.
# Keep a copy of that file somewhere safe: without it, copies already installed can never be updated again.
set -euo pipefail
cd "$(dirname "$0")/.."
key="${1:-$HOME/.config/rubsidian-release/update-key.pem}"
if [ -s assets/update.pub ]; then
  echo "There is a key already. Installed copies would not accept releases signed with another one." >&2
  exit 1
fi
if [ ! -e "$key" ]; then
  (umask 077; mkdir -p "$(dirname "$key")"; openssl genpkey -algorithm ed25519 -out "$key")
fi
gh secret set UPDATE_KEY < "$key"
openssl pkey -in "$key" -pubout -outform DER | tail -c 32 | od -An -tx1 | tr -d ' \n' > assets/update.pub
echo >> assets/update.pub
echo "The private key is in $key: keep a copy of it somewhere safe, and never commit it."
echo "Now commit assets/update.pub."
