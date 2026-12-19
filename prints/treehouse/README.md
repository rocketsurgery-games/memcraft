# Treehouse print

The QR code on the bottom carries the instance's share link (`scripts/share_url.sh`, token in `share-token.txt` at the repo root).

The files for the full-colour print of the treehouse, from `print-export`
(command in the top-level README, "Export a piece of the world for 3D printing").

- `treehouse-lower.3mf`, `treehouse-upper.3mf`: what to upload (3MF, texture
  embedded, mm, z up). The `.zip` files are the same model as OBJ; each holds
  `model.obj`, `model.mtl` and `atlas.png`, in millimetres.
- `ORDER-NOTES.txt`: what to write in the order notes.
- No `.blend` is kept: make one with both pieces stacked in place (textures
  packed, units mm) by `blender --python scripts/print_open.py --
  prints/treehouse/treehouse-lower.zip prints/treehouse/treehouse-upper.zip`.
- `*.preview.png`, `treehouse-lower.bottom.png`: renders of the pieces; the
  bottom one is the underside with the QR code, straight on.
  `scripts/print_check.py` makes them (the bottom as `.bottom.png`).
