# Treehouse print

The QR code on the bottom carries the instance's share link (`scripts/share_url.sh`, token in `share-token.txt` at the repo root).

The files for the full-colour print of the treehouse, from `print-export`
(command in the top-level README, "Export a piece of the world for 3D printing").

- `treehouse-lower.zip`, `treehouse-upper.zip`: what to upload; each holds
  `model.obj`, `model.mtl` and `atlas.png`, in millimetres.
- `ORDER-NOTES.txt`: what to write in the order notes.
- `treehouse.blend`: both pieces stacked in place, textures packed, units mm.
  Press Z → Material Preview to see the colours, Home to frame.
- `*.preview.png`, `treehouse-lower.bottom.png`: renders from `scripts/print_check.py`;
  the bottom one carries the QR code (`zbarimg` reads it).
