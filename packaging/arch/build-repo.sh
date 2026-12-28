#!/usr/bin/env bash
# Signs a package and builds the pacman repository "flash" around it.
# Usage: ARCH_SIGNING_KEY=<armored private key> build-repo.sh <package file> <empty output folder>
set -euo pipefail

pkg="$1"
out="$2"
: "${ARCH_SIGNING_KEY:?is not set}"
here="$(cd "$(dirname "$0")" && pwd)"

mkdir -p "$out"
if [ -n "$(ls -A "$out")" ]; then
  echo "$out is not empty" >&2
  exit 1
fi

GNUPGHOME="$(mktemp -d)"
export GNUPGHOME
trap 'gpgconf --kill gpg-agent || true; rm -rf "$GNUPGHOME"' EXIT
chmod 700 "$GNUPGHOME"
printf '%s\n' "$ARCH_SIGNING_KEY" | gpg --batch --quiet --import

# Users trust the public key in this folder, so a different secret must stop the release here.
fingerprint() { awk -F: '/^fpr/ && !seen++ { print $10 }'; }
key="$(gpg --batch --with-colons --list-secret-keys | fingerprint)"
public="$(gpg --batch --with-colons --show-keys "$here/flash-launcher.asc" | fingerprint)"
if [ "$key" != "$public" ]; then
  echo "ARCH_SIGNING_KEY does not belong to flash-launcher.asc" >&2
  exit 1
fi

cp "$pkg" "$out/"
cd "$out"
file="$(basename "$pkg")"
gpg --batch --local-user "$key" --detach-sign --output "$file.sig" "$file"
repo-add --quiet --sign --key "$key" flash.db.tar.gz "$file"

# Release assets cannot be links; pacman asks for the short names.
for name in db files; do
  rm "flash.$name" "flash.$name.sig"
  mv "flash.$name.tar.gz" "flash.$name"
  mv "flash.$name.tar.gz.sig" "flash.$name.sig"
done

gpg --batch --quiet --verify "$file.sig" "$file"
gpg --batch --quiet --verify flash.db.sig flash.db
