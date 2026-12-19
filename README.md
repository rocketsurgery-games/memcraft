# MemCraft

Resurrecting old Minecraft: Pocket Edition worlds so they can be revisited in a browser.

## Play "My World" in the browser

```sh
cargo run --release -p mcpe2java -- "worlds/My World" out/my-world.zip
```

Then either drag `out/my-world.zip` onto <https://mcraft.fun>, or host the zip at a CORS-enabled URL and open `https://mcraft.fun/?map=<url>`. You spawn where the player last stood.

## Fly through it in our own viewer

A Bevy app that reads the PE world directly; it runs natively or in the browser (WebGL2).

The browser build of `main` is hosted at <https://rocketsurgery-games.github.io/memcraft/>; `.github/workflows/pages.yml` rebuilds it on every push.

```sh
cargo run --release -p memcraft-viewer          # native window, embedded world
cargo run --release -p memcraft-viewer -- "path/to/world"   # native, a world directory
crates/memcraft-viewer/web/build.sh              # browser build -> crates/memcraft-viewer/web/dist
python3 -m http.server -d crates/memcraft-viewer/web/dist
```

Natively, a world directory argument (the folder holding `level.dat` and `db/`) opens that world instead of the embedded one, and Save (in the menu, or Ctrl+S) writes the edited columns back into it. The previous `db/` is first copied to `db.backup-<UTC time>` in the same directory; backups are never deleted. Heights are recomputed for edited columns, but lighting is not, and the saved world has not yet been tried in Pocket Edition itself. The embedded world cannot be saved. The browser build offers a zip of the world to download instead ("Download world (.zip)"), unless it is served by the world server below.

Controls: click to capture the mouse (Esc releases it and opens the menu: Resume, Save (native, with a world directory), and a controls help; the other controls only act while the mouse is captured), WASD to move, Q/E for down/up, Shift to go fast, scroll to change speed, F to switch between flying and walking (walking has gravity and solid blocks; Space jumps), 1-9 to choose a block in the hotbar, B to open the block picker (type to search the catalog, hover for names, click a block to put it in the selected slot, Esc to close), middle click to pick the block in the crosshair into the selected slot, left click to break the block in the crosshair, right click to open or close a door, trapdoor or fence gate, flip a lever or press a button (it pops back after a second or so), edit the four lines of a sign (type, Enter for the next line and to save after the last, Esc to cancel; the text is drawn on the sign), open a chest, furnace, hopper, dispenser or other container (its window shows the hotbar under the slots: click a slot to take its stack into the selected hotbar slot, swapping with what is there, Shift-click to send it to the first free hotbar slot, click a hotbar slot to put its stack into the container, 1-9 to choose the selected slot; stacks of the same item merge up to 64, and the changes are saved with the world; E, Esc or its Close button closes the window, Esc leaves the mouse free, E captures it again), or else to place the selected block against the block in the crosshair. Blocks are textured with Pixel Perfection by XSSheep (CC BY-SA 4.0, see `crates/memcraft-viewer/assets/ATTRIBUTION.md`); blocks the pack doesn't cover fall back to flat colours. Sign text, paintings and item frames in the world are drawn too (paintings and item frames are static: they cannot be targeted or removed). In the browser, `?cam=x,y,z,yaw,pitch` after the page address (natively, the `MEMCRAFT_CAM` environment variable) starts the camera at that spot. The browser build needs `rustup target add wasm32-unknown-unknown` and a `wasm-bindgen-cli` matching the version in `Cargo.lock`.

On a fresh Debian/Ubuntu machine (e.g. a cloud runner), `sh scripts/runner-setup.sh` installs everything above, plus Playwright's Chromium for a headless smoke test of the browser build:

```sh
NODE_PATH=~/tools/drive/node_modules node crates/memcraft-viewer/web/drive.js crates/memcraft-viewer/web/dist out/shots
```

It reports whether a click takes the pointer lock and whether releasing it works, and screenshots the menu (`menu.png`, `menu-controls.png`, `menu-back.png`) and the view before and after turning.

To look at one place instead, start the page (or a native run, through the
`MEMCRAFT_CAM` environment variable) with `?cam=x,y,z,yaw,pitch`, as in
`CAM=119.5,66,12.5,180,12 LEVER=1`: the drive then right-clicks the crosshair
once and screenshots `lever-before.png` and `lever-after.png` (that spot is a
lever of the sample world).

With `PICKER=wool` as well (and a camera aimed at flat ground, such as
`CAM=119.5,67.5,15,180,35 PICKER=wool`) the drive tries the block picker:
it presses B, types the search, clicks the second cell, closes with Esc,
clicks back into the scene, places the picked block, and middle-clicks it to
pick it again. It screenshots `picker-open.png`, `picker-search.png`,
`picker-hover.png`, `picker-picked.png`, `picker-closed.png`,
`picker-placed.png`, and `picker-pickblock.png`.

## Host a world and save edits to it

`memcraft-server` serves the browser build and one world directory, and lets the viewer save its edits into that directory, so a hosted instance persists them. It has no authentication: use it locally or on a trusted LAN.

```sh
crates/memcraft-viewer/web/build.sh
cargo run --release -p memcraft-server -- --world "path/to/world" [--web crates/memcraft-viewer/web/dist] [--addr 127.0.0.1:8080]
```

Open <http://127.0.0.1:8080/> (`--addr 0.0.0.0:8080` serves the LAN). The page finds the server by asking for `/api/world`, loads the server's world instead of the embedded one, and the menu's Save (and Ctrl+S) says "Save to server": it sends only the columns edited since the last save, and the server puts them over its copy of the world, after copying `db/` to `db.backup-<UTC time>` (the same as the native viewer's Save; backups are never deleted). Reloading the page shows the saved edits. Several viewers may edit the same world: a save only replaces its own columns, so the last save of a column wins, and a viewer does not see another's edits until it reloads. The deployment on GitHub Pages has no server behind it, so stays read-only (the embedded world, with the zip download).

The endpoints are `GET /api/world` (the probe: `{"name": ...}`), `GET /api/world/files` (the world's files, packed) and `PUT /api/world/columns` (edited columns, packed; see `mcpe_world::pack_columns`).

## Export a piece of the world for 3D printing

`print-export` turns a box of the world into one sealed, textured solid for full-colour printing (in millimetres, both as a zipped OBJ + MTL + PNG and as a 3MF with the texture embedded), optionally with player figures standing in it, cut in two with a peg joint, and a QR code printed in colour on the bottom. `scripts/print_check.py` re-imports a zip in Blender the way a print shop would, checks that it is closed and in one piece, reports its size, and renders a preview. F3 in the viewer shows the block coordinates to use.

```sh
S=crates/memcraft-viewer/assets/skins
cargo run --release -p memcraft-viewer --bin print-export -- --mm-per-block 8 \
  --figure $S/steve.png@64,95,103 --figure $S/mem.png@65,95,103,s,legs=8 \
  --split-y 94 --qr "$(scripts/share_url.sh)" --qr-size 0.5 --scale 32 \
  59,69,94 70,105,105 out/treehouse.zip
blender -b --python scripts/print_check.py -- out/treehouse-lower.zip [--blend out/lower.blend]
zbarimg out/treehouse-lower.bottom.png   # the QR code, read from a render of the underside
```

The QR code carries this instance's share link, `https://j15r.com/memcraft/#s=<token>`. `scripts/share_url.sh` makes the token once (128 random bits, base64url) and keeps it in `share-token.txt`, committed on purpose: the link names the instance and is not meant to keep anyone out (sign-in will). Keep it stable, since a printed model carries it for good.

## Crates

- `crates/nbt`: NBT reader/writer for both Bedrock (little-endian) and Java (big-endian).
- `crates/mcpe-world`: reads LevelDB-era Pocket Edition worlds (0.9 through 0.17: `LegacyTerrain` and v0 sub-chunks) and writes edited columns back (`WorldWriter`; see the crate docs). It works from an in-memory copy, so the source world is never modified until you `write_dir`, and it builds for `wasm32-unknown-unknown`.
- `crates/memcraft-viewer`: the Bevy 0.19 fly-through viewer. The world is embedded at build time; set `MEMCRAFT_WORLD=<dir>` to use a different one.
- `crates/memcraft-server`: the world server above (axum).
- `crates/mcpe2java`: converts those worlds to Java Edition 1.12.2 Anvil, the last numeric-id version, so the conversion is close to lossless. It recomputes lighting, because PE sub-chunks store none.

`worlds/My World` is a real PE ~0.16 world (2016) and serves as the test fixture: `cargo test`.
