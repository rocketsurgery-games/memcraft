#!/bin/sh
# Builds the browser version into crates/memcraft-viewer/web/dist.
#
# Needs: rustup target add wasm32-unknown-unknown
#        cargo install wasm-bindgen-cli --version <the wasm-bindgen version in Cargo.lock>
# Serve the result with any static server, e.g.
#        python3 -m http.server -d crates/memcraft-viewer/web/dist
set -eu
cd "$(dirname "$0")/../../.."

# getrandom needs to be told to use the browser's crypto API.
RUSTFLAGS='--cfg getrandom_backend="wasm_js"' \
  cargo build --profile wasm-release -p memcraft-viewer --bin memcraft-viewer --target wasm32-unknown-unknown

out=crates/memcraft-viewer/web/dist
rm -rf "$out"
wasm-bindgen --no-typescript --remove-name-section --remove-producers-section --target web --out-dir "$out" --out-name memcraft-viewer \
  target/wasm32-unknown-unknown/wasm-release/memcraft-viewer.wasm
cp crates/memcraft-viewer/web/index.html crates/memcraft-viewer/web/manifest.webmanifest "$out/"
if command -v wasm-opt >/dev/null; then
  # Allow the post-MVP features rustc's wasm32 target emits by default.
  wasm-opt -Oz --enable-bulk-memory --enable-sign-ext --enable-mutable-globals \
    --enable-nontrapping-float-to-int --enable-reference-types --enable-multivalue -o "$out/memcraft-viewer_bg.wasm" "$out/memcraft-viewer_bg.wasm"
fi
# The page names its script and wasm with the build id (see index.html), so a
# cached page and the files it loads always belong together.
wasm="$out/memcraft-viewer_bg.wasm"
sum=$( (sha256sum "$wasm" 2>/dev/null || shasum -a 256 "$wasm") | cut -c1-10)
build="$(git rev-parse --short HEAD 2>/dev/null || echo dev)-$sum"
sed "s/__MEMCRAFT_BUILD__/$build/" crates/memcraft-viewer/web/index.html > "$out/index.html"
echo "build $build"
ls -lh "$out"
