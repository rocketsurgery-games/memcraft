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
# It is kept in share-token.txt at the repo root, committed on purpose: the
# link names the instance, and sign-in (planned) guards it, so it need not be
# secret. A printed model carries it for good, so keep it stable; delete the
# file to make a new one (and re-export anything that carries the old one).
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
file="$root/share-token.txt"
base=${MEMCRAFT_SHARE_BASE:-https://j15r.com/memcraft/}
if [ ! -s "$file" ]; then
    umask 077
    python3 -c 'import secrets; print(secrets.token_urlsafe(16))' >"$file"
fi
printf '%s#s=%s\n' "$base" "$(cat "$file")"
