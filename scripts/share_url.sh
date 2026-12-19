#!/bin/sh
# Prints this instance's share URL, creating its token the first time.
#
#   scripts/share_url.sh            # https://j15r.com/memcraft/#s=<token>
#   print-export ... --qr "$(scripts/share_url.sh)" ...
#
# The token is 128 random bits from the OS CSPRNG, base64url without padding
# (22 characters). It sits in the fragment, so it never reaches the web
# server, CDN logs or Referer headers, and a static page can serve it; the
# page's script reads it from location.hash.
#
# It is kept in share-token.txt at the repo root, which git ignores: the repo
# is public, so the token must never be committed (nor anything that carries
# it, such as an export zip with it in the QR code). Back it up somewhere
# safe; a printed model carries it for good.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
file="$root/share-token.txt"
base=${MEMCRAFT_SHARE_BASE:-https://j15r.com/memcraft/}
if [ ! -s "$file" ]; then
    umask 077
    python3 -c 'import secrets; print(secrets.token_urlsafe(16))' >"$file"
fi
printf '%s#s=%s\n' "$base" "$(cat "$file")"
