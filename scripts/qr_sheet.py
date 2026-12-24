"""Prints the share link's QR code on a US Letter PDF, as vector squares.

    python3 scripts/qr_sheet.py [OUT.pdf]     # needs `segno` (pip install segno)

The link comes from scripts/share_url.sh. One row of 2 x 2 cm squares (cut
along the grey corners), sized to cover 2 x 2 blocks of about 1 cm, and a
row of 2.5 cm ones in case the small ones do not scan. Each square is the
code plus a 2-module white border. A 5 cm ruler checks the print scale:
print at 100% ("Actual size"), not "Fit to page".
"""

import os
import subprocess
import sys

import segno

CM = 72 / 2.54  # PDF points per centimetre
PAGE_W, PAGE_H = 8.5 * 72, 11 * 72
BORDER = 2  # modules of white around the code, inside the cut line


def share_url():
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    return subprocess.run([os.path.join(root, "scripts", "share_url.sh")], check=True, capture_output=True, text=True).stdout.strip()


def code_ops(matrix, x, y, side):
    """PDF drawing for one square: white ground, dark modules merged into runs
    per row, grey corner marks to cut along. (x, y) is the lower left."""
    n = len(matrix) + 2 * BORDER
    m = side / n
    ops = [f"1 g {x:.3f} {y:.3f} {side:.3f} {side:.3f} re f", "0 g"]
    for r, row in enumerate(matrix):
        c = 0
        while c < len(row):
            if row[c]:
                start = c
                while c < len(row) and row[c]:
                    c += 1
                ops.append(f"{x + (BORDER + start) * m:.3f} {y + side - (BORDER + r + 1) * m:.3f} {(c - start) * m:.3f} {m:.3f} re")
            else:
                c += 1
    ops.append("f")
    # Corner marks just outside the square, so a cut along them leaves no grey.
    t, g = 0.25 * CM, 0.08 * CM
    ops.append("0.6 G 0.3 w")
    for cx, cy, dx, dy in [(x, y, -1, -1), (x + side, y, 1, -1), (x, y + side, -1, 1), (x + side, y + side, 1, 1)]:
        ops.append(f"{cx + dx * g:.3f} {cy:.3f} m {cx + dx * (g + t):.3f} {cy:.3f} l S")
        ops.append(f"{cx:.3f} {cy + dy * g:.3f} m {cx:.3f} {cy + dy * (g + t):.3f} l S")
    return ops


def text(x, y, size, s):
    s = s.replace("\\", "\\\\").replace("(", "\\(").replace(")", "\\)")
    return f"BT /F1 {size} Tf 0 g {x:.3f} {y:.3f} Td ({s}) Tj ET"


def page(url):
    qr = segno.make(url, error="l", boost_error=False)
    matrix = [list(row) for row in qr.matrix]
    left, top = 2 * CM, PAGE_H - 2 * CM
    ops = [text(left, top, 14, "MemCraft share link"), text(left, top - 16, 8, url),
           text(left, top - 28, 8, f"QR version {qr.version}, {len(matrix)} x {len(matrix)} modules. Print at 100% (Actual size); the ruler should measure 5 cm.")]
    # 5 cm ruler with 1 cm ticks.
    ry = top - 2.0 * CM
    ops.append("0 G 0.5 w")
    ops.append(f"{left:.3f} {ry:.3f} m {left + 5 * CM:.3f} {ry:.3f} l S")
    for i in range(6):
        ops.append(f"{left + i * CM:.3f} {ry:.3f} m {left + i * CM:.3f} {ry + 0.25 * CM:.3f} l S")
    ops.append(text(left + 5 * CM + 6, ry - 2, 8, "5 cm"))
    y = ry - 1.5 * CM
    for side_cm, count, label in [(2.0, 6, "2 x 2 cm"), (2.0, 6, "2 x 2 cm (spares)"), (2.5, 5, "2.5 x 2.5 cm, if the small ones do not scan")]:
        side = side_cm * CM
        ops.append(text(left, y, 9, label))
        y -= 0.4 * CM + side
        for i in range(count):
            ops += code_ops(matrix, left + i * (side + 0.8 * CM), y, side)
        y -= 1.0 * CM
    return "\n".join(ops), qr.version


def pdf(content):
    objs = [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_W:.0f} {PAGE_H:.0f}] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>",
        f"<< /Length {len(content.encode())} >>\nstream\n{content}\nendstream",
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ]
    out = b"%PDF-1.4\n"
    offsets = []
    for i, o in enumerate(objs, 1):
        offsets.append(len(out))
        out += f"{i} 0 obj\n{o}\nendobj\n".encode()
    xref = len(out)
    out += f"xref\n0 {len(objs) + 1}\n0000000000 65535 f \n".encode()
    out += "".join(f"{o:010d} 00000 n \n" for o in offsets).encode()
    out += f"trailer\n<< /Size {len(objs) + 1} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode()
    return out


def main():
    out = sys.argv[1] if len(sys.argv) > 1 else "prints/treehouse/share-qr.pdf"
    content, version = page(share_url())
    with open(out, "wb") as f:
        f.write(pdf(content))
    print(f"wrote {out} (QR version {version})")


main()
