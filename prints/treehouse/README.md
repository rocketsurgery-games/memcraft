# Treehouse print

> [!NOTE]
> These files are a public preview: their QR code reads plain `https://j15r.com/memcraft`. The files to order carry the instance's share link instead, so they stay out of git (the repo is public). Make them with the README command, which takes the link from `scripts/share_url.sh`.

The files for the full-colour print of the treehouse, from `print-export`
(command in the top-level README, "Export a piece of the world for 3D printing").

- `treehouse-lower.zip`, `treehouse-upper.zip`: the model; each holds
  `model.obj`, `model.mtl` and `atlas.png`, in millimetres.
- `ORDER-NOTES.txt`: what to write in the order notes.
- `treehouse.blend`: both pieces stacked in place, textures packed, units mm.
  Press Z → Material Preview to see the colours, Home to frame.
- `*.preview.png`, `treehouse-lower.bottom.png`: renders from `scripts/print_check.py`;
  the bottom one carries the QR code (`zbarimg` reads it).
