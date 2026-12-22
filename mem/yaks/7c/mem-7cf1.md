---
id: mem-7cf1
title: Export the world as a full-colour 3D print
status: shorn
type: feature
priority: 2
created: '2026-12-19T17:48:41Z'
tags:
- print
---

Export a box of the world as a full-colour 3D print for JLC3DP: OBJ + MTL + PNG, zipped, in millimetres. The first print is the treehouse, with Steve and Mem standing on the deck and a QR code for `https://j15r.com/memcraft` on the bottom.

## Where things are

- Current files to order: [prints/treehouse](../prints/treehouse) (zips, order notes, assembled `.blend`, renders; its `README.md` lists them).
- Exporter: [print-export.rs](../crates/memcraft-viewer/src/bin/print-export.rs)
- Blender check, preview and underside render: [scripts/print_check.py](../scripts/print_check.py)
- Assemble pieces into one scene: [scripts/print_open.py](../scripts/print_open.py)
- How to run it: the top-level `README.md`, "Export a piece of the world for 3D printing".

## Current export

```sh
S=crates/memcraft-viewer/assets/skins
cargo run --release -p memcraft-viewer --bin print-export -- --mm-per-block 8 \
  --figure $S/steve.png@64,95,103 --figure $S/mem.png@65,95,103,s,legs=8 \
  --split-y 94 --qr https://j15r.com/memcraft --qr-size 0.5 --scale 32 \
  59,69,94 70,105,105 out/treehouse.zip
```

- 8 mm per block, cut below the y=94 deck into two pieces joined by a 4 mm peg in a 5 mm socket.
- Lower: 96 x 204 x 96 mm, 406 cm3. Upper: 80 x 96 x 88 mm, 142 cm3.
- Both are one closed piece in Blender; textures set to Closest.

## Open

- [ ] Order: upload both zips with `ORDER-NOTES.txt`; ask for a preview if review finds problems.
- [ ] Brightness: maybe re-export with `--gain 1.1`, since resin prints come out darker.
- [ ] If the upload is too large (OBJs 31 MB and 12 MB unzipped), merge coplanar faces of the same texel.
- [ ] Copy `prints/treehouse` again after any re-export.

#### 2026-12-19T17:48:47Z

*print-export · kind: move · from: hairy · to: shaving · thread: ksQQWVBqr6aBSb6UN5q9vqR9EpLOALLdjJIBxBCA0aLJyrhJPreUvVwLftHG*

moved: hairy -> shaving

#### 2026-12-19T17:48:47Z

*print-export*

Progress so far, all on `main` and pushed (`b195cf9..6d7476b`):

- `29958d1`: `print-export` (sealed, textured solid; figures from skins; split with peg), `scripts/print_check.py`, Steve and Mem skins.
- `06a1ff8`: `--qr` prints a QR code in colour on the flat bottom.
- `ea9fb58`: pieces record their offset; `scripts/print_open.py` assembles them in Blender.
- `737709a`: `--qr-size` (now 0.5, 49.5 mm), a check for walls under 2 mm, and an underside render that `zbarimg` reads.
- `6d7476b`: the files to order in [prints/treehouse](../prints/treehouse).

Checks: 183 viewer and 26 exporter tests pass; Blender reports both pieces closed and single; `zbarimg` decodes the QR from the underside render. Not yet checked on a real print.

Next: Joel places the order.

#### 2026-12-19T19:20:31Z

*print-export*

The QR code now carries the instance's share link (format in mem-1a09) instead of plain `https://j15r.com/memcraft`: `--qr "$(scripts/share_url.sh)"`.

- Version 3 (29 x 29 modules), 1.5 mm modules, 55.5 mm square on the lower piece's base. `zbarimg` decodes the exact link from the underside render, and Blender still reports the lower piece as one closed part.
- The order files in `out/order/` were refreshed with it. They stay out of git because the repo is public. [prints/treehouse](../prints/treehouse) is now a public preview with the plain URL.
- Before ordering: `j15r.com/memcraft` currently returns 404.

#### 2026-12-19T19:30:23Z

*print-export · commit: 59a1243*

Settled the share link for the print, and regenerated the order files from `59a1243`.

- URL: `https://j15r.com/memcraft/#s=<token>`, where the token is the contents of `share-token.txt` at the root of the memcraft checkout on j15r (from `scripts/share_url.sh`).
- Token fingerprint: `sha256(token)[:12] = a129885b2014`. Check it with `printf %s "$(cat share-token.txt)" | sha256sum | cut -c1-12`.
- The token itself isn't in this note, because this farm is pushed to the public memcraft repo. Keep a backup copy somewhere private.

Order files in `out/order/` (local only): `treehouse-lower.zip`, `treehouse-upper.zip`, `ORDER-NOTES.txt`, and `treehouse.blend` with both pieces assembled.

- QR: version 3, 29 x 29 modules of 1.5 mm, 55.5 mm square. `zbarimg` decodes the exact share URL from the underside render.
- Lower: 96 x 204 x 96 mm, 406 cm3. Upper: 80 x 96 x 88 mm, 142 cm3. Blender reports both as one closed part each, with 4K-scale textures set to Closest.
- Still to do before ordering: publish a page at `j15r.com/memcraft` (currently 404).

#### 2026-12-19T19:42:55Z

*print-export*

The share token is now committed (Joel: it names the instance and doesn't need to be secret, since sign-in will guard it).

- URL: `https://j15r.com/memcraft/#s=66u5-X4s2pIpHenIt2TiQQ`
- Token: `66u5-X4s2pIpHenIt2TiQQ`, in [share-token.txt](../share-token.txt) (fingerprint `a129885b2014`).
- The order files are in [prints/treehouse](../prints/treehouse): both zips, `ORDER-NOTES.txt`, the assembled `treehouse.blend` and the renders. The committed underside render decodes to the URL above.

#### 2026-12-19T22:17:46Z

*print-export · commit: 036524d*

The meshes are now merged (`036524d`). Each exposed cell face used to be its own quad. Now the exporter merges cell faces into greedy rectangles wherever they share a plane and one continuous stretch of texture. Neighbouring corners are added on shared edges, so there are no T-junctions.

- Lower: 413,768 quads → 9,318 faces; zip 6.5 MB → 0.1 MB. Upper: 159,112 → 3,269 faces; zip 2.5 MB → 0.05 MB.
- Checked on the exported zips in Python: 0 bad edges, 0 degenerate triangles, volumes unchanged (406.3 and 142.1 cm3). OpenCV decodes the share URL from a rasterized underside.
- New unit test: merged top faces keep every cell on its original texel. All 27 exporter tests pass.
- Not yet run: Blender's `print_check.py` on these zips (no Blender on the laptop). The `.blend` of the old mesh was dropped from `prints/treehouse`; `scripts/print_open.py` makes a new one.

#### 2026-12-19T22:57:54Z

*print-export · commit: 2905dd4*

Added a 3MF export (`2905dd4`) so the model can go to Xometry and other US full-colour shops that don't take OBJ. Each piece now also comes out as `treehouse-<piece>.3mf`: the same mesh with the texture embedded (Materials extension, nearest filtering), in mm, Z-up.

- lib3mf 2.5 reads both in strict mode with 0 warnings. Both are manifold and oriented and every triangle is textured. Lower 96 x 96 x 204 mm, 406.3 cm3; upper 80 x 88 x 96 mm, 142.1 cm3.
- The QR code decodes from the underside the 3MF describes, and a front render shows the skins in place.
- In [prints/treehouse](../prints/treehouse) along with order notes for both formats.

US full-colour shortlist for a Christmas rush: Xometry (PolyJet, 3MF), Craftcloud (marketplace; US filter, express), Custom Color 3D in Chicago (HP 580 colour nylon, takes OBJ), 3DMakerWorld in Kansas (HP 580). Locally: PrintForm in Alpharetta (call about their full-colour sandstone printing).

#### 2026-12-22T18:45:04Z

*Joel Webber · kind: move · from: shaving · to: shorn*

moved: shaving -> shorn

#### 2026-12-22T18:45:04Z

*Joel Webber · kind: change*

Have good output for now.
