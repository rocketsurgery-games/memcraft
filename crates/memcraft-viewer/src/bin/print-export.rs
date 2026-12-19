//! Exports a box of the world as one sealed, textured solid for full-colour 3D
//! printing, in millimetres, in two forms of the same model: `OUT.zip`
//! (`model.obj`, `model.mtl` and `atlas.png`) and `OUT.3mf` (3MF with the
//! texture embedded, z up).
//!
//! ```sh
//! S=crates/memcraft-viewer/assets/skins
//! cargo run --release -p memcraft-viewer --bin print-export -- --mm-per-block 8 \
//!     --figure $S/steve.png@64,95,103 --figure $S/mem.png@65,95,103,s,legs=8 \
//!     --split-y 94 --qr https://j15r.com/memcraft --qr-size 0.5 --scale 32 \
//!     59,69,94 70,105,105 out/treehouse.zip
//! blender -b --python scripts/print_check.py -- out/treehouse-upper.zip
//! ```
//!
//! The corners are inclusive block coordinates (F3 in the viewer shows them).
//! Options: `--world DIR` (default: the sample world), `--mm-per-block 10`,
//! `--scale 16` (atlas pixels per texel), `--gain 1.0` (brightens the colours),
//! `--figure` (a player built from a 64x64 classic skin, standing in a block),
//! `--split-y` (two pieces joined by a peg), `--qr TEXT` and `--qr-size F`
//! (a QR code on the bottom, F of its width). Each piece's report ends with
//! any walls under the 2 mm minimum. See [`USAGE`].
//!
//! Characters are boxes on the same texel grid, with the skin's outer layer
//! painted onto the body (no floating shell); shorter ones get shorter legs
//! rather than a smaller scale, so their limbs stay printable.
//!
//! How it works: the box is filled into a grid with one cell per texel (a
//! sixteenth of a block), using the same block shapes as the viewer. Plants,
//! torches and other crossed sprites are left out; leaves, glass and water are
//! solid. The grid is then made printable:
//!
//! - wherever cells touch only along an edge or at a corner (which would give
//!   a mesh that is not a proper surface there), the gap is filled in;
//! - enclosed air pockets (caves) are filled, since they could not be printed
//!   hollow anyway;
//! - only the largest connected piece is kept, so nothing floats.
//!
//! The exposed cell faces are merged into as few rectangles as keep every
//! cell on its texel: one per run of a block face, skin patch or QR code that
//! maps onto one stretch of its picture, so a full block face is one face, not
//! 256. Corners of neighbouring rectangles are put on the edges they touch, so
//! the mesh stays closed with shared vertices and no T-junctions. The texture
//! is an atlas holding each used texture once, enlarged with nearest-neighbour
//! and made fully opaque. Biome tints are already baked into
//! the viewer's atlas; no lighting is.

#[allow(dead_code)]
#[path = "../blocks.rs"]
mod blocks;
#[allow(dead_code)]
#[path = "../mesh.rs"]
mod mesh;

use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;
use std::io::{Cursor, Write as _};
use std::path::PathBuf;

use blocks::{atlas, look, model, Box16, Shape, Tile, FULL_BLOCK};
use mcpe_world::World;
use mesh::{face_uv, FACES};

/// Cells per block edge: one per texel.
const N: i32 = 16;

/// JLC3DP's minimum wall for full-colour parts around 100 mm.
const MIN_WALL_MM: f32 = 2.0;

struct Options {
    world: PathBuf,
    lo: [i32; 3],
    hi: [i32; 3],
    out: PathBuf,
    mm_per_block: f32,
    scale: usize,
    gain: f32,
    figures: Vec<Figure>,
    split: Option<i32>,
    qr: Option<String>,
    qr_size: f32,
}

const USAGE: &str = "usage: print-export [--world DIR] [--mm-per-block 10] [--scale 16] [--gain 1.0]
                    [--figure SKIN.png@X,Y,Z[,FACING][,legs=N]]... [--split-y Y] [--qr TEXT [--qr-size 1.0]]
                    X0,Y0,Z0 X1,Y1,Z1 OUT.zip
  --figure: a player standing in block X,Y,Z (feet on its floor), FACING one of
            s (+z, default), w (-x), n (-z), e (+x); legs=8 for a shorter one
  --split-y: cut into two pieces, blocks below Y and from Y up, joined by a peg
            in the middle of the cut; writes OUT-lower.zip and OUT-upper.zip
  --qr: a QR code of TEXT (a URL) printed in colour on the bottom, centred
  --qr-size: its width as a fraction of the bottom's, to the nearest whole
            number of cells per module; 1.0 is as large as the bottom allows";

/// Reads `SKIN.png@X,Y,Z[,FACING][,legs=N]`.
fn parse_figure(s: &str) -> Result<Figure, String> {
    let (skin, rest) = s.split_once('@').ok_or(format!("--figure {s}: expected SKIN.png@X,Y,Z"))?;
    let fields: Vec<&str> = rest.split(',').map(str::trim).collect();
    if fields.len() < 3 {
        return Err(format!("--figure {s}: expected X,Y,Z after @"));
    }
    let mut block = [0; 3];
    for (b, f) in block.iter_mut().zip(&fields) {
        *b = f.parse().map_err(|e| format!("--figure {s}: {f}: {e}"))?;
    }
    let (mut turns, mut legs) = (0, 12);
    for f in &fields[3..] {
        match *f {
            "s" => turns = 0,
            "w" => turns = 1,
            "n" => turns = 2,
            "e" => turns = 3,
            _ => match f.strip_prefix("legs=") {
                Some(n) => legs = n.parse().ok().filter(|n| (1..=12).contains(n)).ok_or(format!("--figure {s}: legs must be 1..=12"))?,
                None => return Err(format!("--figure {s}: unknown {f:?}")),
            },
        }
    }
    let skin = Skin::load(std::path::Path::new(skin))?;
    Ok(Figure { skin, block, centre: [8, 8], turns, legs })
}

fn parse_args() -> Result<Options, String> {
    let mut world = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../worlds/My World"));
    let (mut mm_per_block, mut scale, mut gain) = (10.0, 16, 1.0);
    let (mut figures, mut split, mut qr, mut qr_size) = (Vec::new(), None, None, 1.0);
    let mut rest = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut value = || args.next().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "--world" => world = value()?.into(),
            "--mm-per-block" => mm_per_block = value()?.parse().map_err(|e| format!("--mm-per-block: {e}"))?,
            "--scale" => scale = value()?.parse().map_err(|e| format!("--scale: {e}"))?,
            "--gain" => gain = value()?.parse().map_err(|e| format!("--gain: {e}"))?,
            "--figure" => figures.push(parse_figure(&value()?)?),
            "--qr" => qr = Some(value()?),
            "--qr-size" => {
                qr_size = value()?.parse().ok().filter(|f: &f32| *f > 0.0 && *f <= 1.0).ok_or("--qr-size: expected a fraction in (0, 1]")?
            }
            "--split-y" => split = Some(value()?.parse().map_err(|e| format!("--split-y: {e}"))?),
            _ => rest.push(a),
        }
    }
    let [a, b, out] = <[String; 3]>::try_from(rest).map_err(|_| USAGE.to_string())?;
    let corner = |s: &str| -> Result<[i32; 3], String> {
        let v: Vec<i32> = s.split(',').map(|t| t.trim().parse()).collect::<Result<_, _>>().map_err(|e| format!("{s}: {e}"))?;
        <[i32; 3]>::try_from(v).map_err(|_| format!("{s}: expected X,Y,Z"))
    };
    let (a, b) = (corner(&a)?, corner(&b)?);
    let lo = [0, 1, 2].map(|i| a[i].min(b[i]));
    let hi = [0, 1, 2].map(|i| a[i].max(b[i]));
    if let Some(y) = split
        && !(lo[1] < y && y <= hi[1])
    {
        return Err(format!("--split-y {y} must be above the box's bottom ({}) and at most its top ({})", lo[1], hi[1]));
    }
    Ok(Options { world, lo, hi, out: out.into(), mm_per_block, scale, gain, figures, split, qr, qr_size })
}

fn main() {
    let opts = parse_args().unwrap_or_else(|e| {
        eprintln!("{e}\n{USAGE}");
        std::process::exit(2);
    });
    let world = World::open_dir(&opts.world).unwrap_or_else(|e| {
        eprintln!("error: opening {}: {e}", opts.world.display());
        std::process::exit(1);
    });
    let report = export(&world, &opts).unwrap_or_else(|e| {
        eprintln!("error: {e}");
        std::process::exit(1);
    });
    print!("{report}");
}

/// What a cell is made of; a cell stores its index in [`Materials`] plus one.
#[derive(Clone, Copy, Debug)]
enum Mat {
    /// A block of the world, `(id, data)`.
    Block(u8, u8),
    /// A body part of a character, an index into [`Figures::parts`].
    Part(usize),
}

#[derive(Default)]
struct Materials {
    list: Vec<Mat>,
    index: HashMap<(u8, u8), u16>,
}

impl Materials {
    fn block(&mut self, block: (u8, u8)) -> u16 {
        *self.index.entry(block).or_insert_with(|| {
            self.list.push(Mat::Block(block.0, block.1));
            self.list.len() as u16
        })
    }

    fn part(&mut self, part: usize) -> u16 {
        self.list.push(Mat::Part(part));
        self.list.len() as u16
    }
}

/// Cells of the box with one empty cell of padding on every side; `0` is
/// empty, anything else a material. `rows` limits which rows may be filled
/// in (a piece of a split model may not grow past its cut).
#[derive(Clone)]
struct Grid {
    size: [i32; 3],
    cells: Vec<u16>,
    rows: std::ops::Range<i32>,
}

impl Grid {
    fn new(inner: [i32; 3]) -> Self {
        let size = inner.map(|n| n + 2);
        Grid { size, cells: vec![0; (size[0] * size[1] * size[2]) as usize], rows: 1..size[1] - 1 }
    }

    fn index(&self, [x, y, z]: [i32; 3]) -> usize {
        ((y * self.size[2] + z) * self.size[0] + x) as usize
    }

    fn contains(&self, p: [i32; 3]) -> bool {
        (0..3).all(|a| (0..self.size[a]).contains(&p[a]))
    }

    /// Inside the box proper, not the padding.
    fn fillable(&self, p: [i32; 3]) -> bool {
        (0..3).all(|a| (1..self.size[a] - 1).contains(&p[a])) && self.rows.contains(&p[1])
    }

    fn get(&self, p: [i32; 3]) -> u16 {
        if self.contains(p) { self.cells[self.index(p)] } else { 0 }
    }

    fn set(&mut self, p: [i32; 3], m: u16) {
        let i = self.index(p);
        self.cells[i] = m;
    }

    fn points(&self) -> impl Iterator<Item = [i32; 3]> + use<> {
        let [sx, sy, sz] = self.size;
        (0..sy).flat_map(move |y| (0..sz).flat_map(move |z| (0..sx).map(move |x| [x, y, z])))
    }
}

const NEIGHBOURS: [[i32; 3]; 6] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];

fn add(p: [i32; 3], d: [i32; 3]) -> [i32; 3] {
    [p[0] + d[0], p[1] + d[1], p[2] + d[2]]
}

/// The boxes a block fills, in sixteenths, for printing: what the viewer
/// draws, minus the flat crossed sprites. Fences are thickened so no post or
/// rail is thinner than `min_px` sixteenths (see [`thicken`]).
fn print_boxes(world: &World, [x, y, z]: [i32; 3], min_px: u8) -> Vec<Box16> {
    let (id, data) = world.block(x, y, z);
    match look(id, data).shape {
        Shape::Air | Shape::Cross => vec![],
        Shape::Cube | Shape::Translucent => vec![FULL_BLOCK],
        Shape::Partial(h) => vec![[0, 0, 0, 16, ((h * 16.0).round() as u8).clamp(1, 16), 16]],
        Shape::Boxes => {
            let boxes = model(id, data, &|dx, dy, dz| world.block(x + dx, y + dy, z + dz)).visual;
            if matches!(id, 85 | 113 | 188..=192) { boxes.iter().map(|&b| thicken(b, min_px)).collect() } else { boxes.to_vec() }
        }
    }
}

/// `b` grown about its centre to at least `min` sixteenths on every axis it
/// does not already span the block on, staying inside the block. Fence rails
/// (2x3 px) and posts (4 px) would otherwise print thinner than the shop's
/// minimum wall.
fn thicken(mut b: Box16, min: u8) -> Box16 {
    let min = min.min(16);
    for a in 0..3 {
        let (lo, hi) = (b[a], b[a + 3]);
        if hi - lo >= min {
            continue;
        }
        let grow = min - (hi - lo);
        let lo = lo.saturating_sub(grow / 2).min(16 - min);
        (b[a], b[a + 3]) = (lo, lo + min);
    }
    b
}

/// Fills the grid from the world: the cell for block offset `b` and
/// sixteenth `s` is `1 + b * N + s` on each axis.
fn fill(world: &World, lo: [i32; 3], hi: [i32; 3], min_px: u8, materials: &mut Materials) -> Grid {
    let blocks = [0, 1, 2].map(|a| hi[a] - lo[a] + 1);
    let mut grid = Grid::new(blocks.map(|n| n * N));
    for by in 0..blocks[1] {
        for bz in 0..blocks[2] {
            for bx in 0..blocks[0] {
                let pos = [lo[0] + bx, lo[1] + by, lo[2] + bz];
                let boxes = print_boxes(world, pos, min_px);
                if boxes.is_empty() {
                    continue;
                }
                let m = materials.block(world.block(pos[0], pos[1], pos[2]));
                for b in boxes {
                    let top = b[4].min(16);
                    for y in b[1]..top {
                        for z in b[2]..b[5] {
                            for x in b[0]..b[3] {
                                let p = [1 + bx * N + x as i32, 1 + by * N + y as i32, 1 + bz * N + z as i32];
                                grid.set(p, m);
                            }
                        }
                    }
                }
            }
        }
    }
    grid
}

/// Whether the cells of a 2x2x2 window, given as a bit mask of the filled
/// ones (bit `x + 2y + 4z`), meet the way a proper surface needs: the filled
/// cells connected through shared faces, and the empty ones too. Otherwise two
/// pieces touch only along an edge or at a corner, or an empty pocket does.
fn well_composed(mask: u8) -> bool {
    let connected = |set: u8| -> bool {
        if set == 0 {
            return true;
        }
        let start = set.trailing_zeros() as u8;
        let (mut seen, mut todo) = (1u8 << start, vec![start]);
        while let Some(c) = todo.pop() {
            for bit in [1, 2, 4] {
                let n = c ^ bit;
                if set & (1 << n) != 0 && seen & (1 << n) == 0 {
                    seen |= 1 << n;
                    todo.push(n);
                }
            }
        }
        seen == set
    };
    connected(mask) && connected(!mask)
}

/// Fills every window that is not [`well_composed`] until all are, and
/// returns how many cells that added.
fn seal(grid: &mut Grid) -> usize {
    let ok: [bool; 256] = std::array::from_fn(|m| well_composed(m as u8));
    let corners: [[i32; 3]; 8] = std::array::from_fn(|i| [(i & 1) as i32, (i >> 1 & 1) as i32, (i >> 2 & 1) as i32]);
    let mut added = 0;
    loop {
        let mut changed = 0;
        let [sx, sy, sz] = grid.size;
        for y in 0..sy - 1 {
            for z in 0..sz - 1 {
                for x in 0..sx - 1 {
                    let cells = corners.map(|c| grid.get(add([x, y, z], c)));
                    let mask = cells.iter().enumerate().fold(0u8, |m, (i, &c)| if c != 0 { m | 1 << i } else { m });
                    if ok[mask as usize] {
                        continue;
                    }
                    let m = cells[mask.trailing_zeros() as usize];
                    for (c, cell) in corners.iter().zip(cells) {
                        let p = add([x, y, z], *c);
                        if cell == 0 && grid.fillable(p) {
                            grid.set(p, m);
                            changed += 1;
                        }
                    }
                }
            }
        }
        if changed == 0 {
            return added;
        }
        added += changed;
    }
}

/// Marks with `true` the cells reachable from `start` through face-adjacent
/// cells for which `pass` holds.
fn flood(grid: &Grid, start: [i32; 3], pass: impl Fn(u16) -> bool) -> Vec<bool> {
    let mut seen = vec![false; grid.cells.len()];
    let mut todo = VecDeque::from([start]);
    seen[grid.index(start)] = true;
    while let Some(p) = todo.pop_front() {
        for d in NEIGHBOURS {
            let n = add(p, d);
            if grid.contains(n) && !seen[grid.index(n)] && pass(grid.get(n)) {
                seen[grid.index(n)] = true;
                todo.push_back(n);
            }
        }
    }
    seen
}

/// Fills air the outside cannot reach (caves, sealed rooms) and returns how
/// many cells that took. They are never seen, so their material is arbitrary.
fn fill_pockets(grid: &mut Grid) -> usize {
    let outside = flood(grid, [0, 0, 0], |c| c == 0);
    let mut filled = 0;
    for p in grid.points() {
        let i = grid.index(p);
        if grid.cells[i] == 0 && !outside[i] {
            grid.cells[i] = 1;
            filled += 1;
        }
    }
    filled
}

/// Keeps only the largest face-connected piece; returns the sizes of the
/// pieces removed, in cells.
fn keep_largest(grid: &mut Grid) -> Vec<usize> {
    let mut piece = vec![0u32; grid.cells.len()];
    let mut sizes = vec![0usize]; // piece 0: none
    for p in grid.points() {
        let i = grid.index(p);
        if grid.cells[i] == 0 || piece[i] != 0 {
            continue;
        }
        let id = sizes.len() as u32;
        let (mut todo, mut size) = (vec![p], 0);
        piece[i] = id;
        while let Some(q) = todo.pop() {
            size += 1;
            for d in NEIGHBOURS {
                let n = add(q, d);
                if grid.get(n) != 0 && piece[grid.index(n)] == 0 {
                    piece[grid.index(n)] = id;
                    todo.push(n);
                }
            }
        }
        sizes.push(size);
    }
    let Some(largest) = (1..sizes.len()).max_by_key(|&i| sizes[i]) else {
        return vec![];
    };
    for (c, &id) in grid.cells.iter_mut().zip(&piece) {
        if id != 0 && id as usize != largest {
            *c = 0;
        }
    }
    let mut removed: Vec<usize> = (1..sizes.len()).filter(|&i| i != largest).map(|i| sizes[i]).collect();
    removed.sort_unstable_by(|a, b| b.cmp(a));
    removed
}

/// What a face shows, as a 16x16 patch of texels on the print atlas.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Paint {
    /// An atlas tile multiplied by a colour (white for textured blocks, the
    /// block's colour on the white tile for the rest).
    Tile(Tile, [u8; 3]),
    /// Extra image `n` of the atlas: the figures' skins, then the QR code.
    Image(usize),
}

fn paint(block: (u8, u8), face: usize) -> Paint {
    let l = look(block.0, block.1);
    Paint::Tile(l.tiles[face], l.color.map(|c| (c * 255.0).round().clamp(0.0, 255.0) as u8))
}

// The QR code on the bottom.

/// Modules of white margin a QR code needs around it to scan.
const QUIET: usize = 4;

/// A QR code laid on the bottom face of the model: which bottom cells show
/// which module. Purely colour: the bottom stays flat.
struct QrPatch {
    text: String,
    /// Index of its picture among the atlas's extra images.
    image: usize,
    /// Modules per side, without the quiet zone.
    size: usize,
    modules: Vec<bool>,
    /// Grid cells per module.
    module: i32,
    /// The grid cell at the picture's top-left as seen from below (min x,
    /// max z), quiet zone included, and the bottom row.
    origin: [i32; 2],
    row: i32,
}

impl QrPatch {
    /// The smallest QR code of `text` (byte mode, error correction raised as
    /// far as that size allows), centred on the bottom row on a fully solid,
    /// flat square. Its width is `fraction` of the bottom's narrower side,
    /// rounded to a whole number of cells per module, and shrunk further if
    /// the square there is not solid.
    fn place(grid: &Grid, text: &str, image: usize, cell_mm: f32, fraction: f32) -> Result<QrPatch, String> {
        use qrcodegen::{QrCode, QrCodeEcc};
        let code = QrCode::encode_text(text, QrCodeEcc::Low).map_err(|_| format!("--qr {text:?}: too long for a QR code"))?;
        let size = code.size() as usize;
        let modules = (0..size * size).map(|i| code.get_module((i % size) as i32, (i / size) as i32)).collect();
        let row = 1;
        let solid = |x: i32, z: i32| grid.get([x, row, z]) != 0;
        // The bottom's extent.
        let (mut lo, mut hi) = ([i32::MAX; 2], [i32::MIN; 2]);
        for z in 0..grid.size[2] {
            for x in 0..grid.size[0] {
                if solid(x, z) {
                    (lo, hi) = ([lo[0].min(x), lo[1].min(z)], [hi[0].max(x), hi[1].max(z)]);
                }
            }
        }
        if lo[0] > hi[0] {
            return Err("--qr: the piece has no bottom".into());
        }
        let span = (size + 2 * QUIET) as i32;
        let width = (hi[0] - lo[0] + 1).min(hi[1] - lo[1] + 1);
        let biggest = width / span;
        let wanted = ((fraction * width as f32 / span as f32).round() as i32).min(biggest);
        // At least a millimetre per module, or phones will not read it.
        let smallest = ((1.0 / cell_mm).ceil() as i32).max(1);
        for module in (smallest..=wanted.max(smallest)).rev() {
            let side = span * module;
            let x0 = (lo[0] + hi[0] + 1 - side) / 2;
            let z0 = (lo[1] + hi[1] + 1 - side) / 2;
            if (z0..z0 + side).all(|z| (x0..x0 + side).all(|x| solid(x, z) && grid.get([x, row - 1, z]) == 0)) {
                return Ok(QrPatch { text: text.into(), image, size, modules, module, origin: [x0, z0 + side - 1], row });
            }
        }
        Err(format!("--qr: no flat, solid square on the bottom big enough for {span} modules of 1 mm"))
    }

    /// The picture: one texel per module, quiet zone included; dark modules
    /// black, the rest white.
    fn image(&self) -> Image {
        let n = self.size + 2 * QUIET;
        let rgb = (0..n * n)
            .map(|i| {
                let (x, y) = ((i % n) as isize - QUIET as isize, (i / n) as isize - QUIET as isize);
                let dark = (0..self.size as isize).contains(&x) && (0..self.size as isize).contains(&y) && self.modules[y as usize * self.size + x as usize];
                if dark { [0, 0, 0] } else { [255, 255, 255] }
            })
            .collect();
        Image { w: n, h: n, rgb }
    }

    /// The texel `(x, y)` of the picture the bottom face of cell `p` shows,
    /// if it is under the code.
    #[cfg(test)]
    fn texel(&self, p: [i32; 3]) -> Option<(u8, u8)> {
        self.cell(p).map(|(dx, dz)| ((dx / self.module) as u8, (dz / self.module) as u8))
    }

    /// Where cell `p` sits under the code, in cells from the picture's
    /// top-left corner `(x right, y down)`, if it is under it: texel
    /// `cell / module`.
    fn cell(&self, p: [i32; 3]) -> Option<(i32, i32)> {
        if p[1] != self.row {
            return None;
        }
        let n = (self.size + 2 * QUIET) as i32 * self.module;
        let (dx, dz) = (p[0] - self.origin[0], self.origin[1] - p[2]);
        ((0..n).contains(&dx) && (0..n).contains(&dz)).then_some((dx, dz))
    }
}

// Characters.

/// A Minecraft player skin, 64x64 RGBA, with the outer layer (hat, jacket,
/// sleeves, trousers) already painted over the body wherever it is opaque.
struct Skin(Vec<[u8; 4]>);

impl Skin {
    fn load(path: &std::path::Path) -> Result<Skin, String> {
        let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16 | png::Transformations::ALPHA);
        let mut reader = decoder.read_info().map_err(|e| format!("{}: {e}", path.display()))?;
        let mut buf = vec![0; reader.output_buffer_size().ok_or("skin too large")?];
        let info = reader.next_frame(&mut buf).map_err(|e| format!("{}: {e}", path.display()))?;
        if (info.width, info.height) != (64, 64) {
            return Err(format!("{}: a skin must be 64x64, not {}x{}", path.display(), info.width, info.height));
        }
        let channels = info.color_type.samples();
        let px: Vec<[u8; 4]> = buf[..info.buffer_size()]
            .chunks(channels)
            .map(|p| match channels {
                4 => [p[0], p[1], p[2], p[3]],
                2 => [p[0], p[0], p[0], p[1]],
                _ => unreachable!("ALPHA adds an alpha channel"),
            })
            .collect();
        let mut skin = Skin(px);
        skin.flatten_overlay();
        Ok(skin)
    }

    fn at(&self, x: usize, y: usize) -> [u8; 4] {
        self.0[y * 64 + x]
    }

    /// Paints each opaque texel of the outer layer onto the matching texel
    /// of the body, so the print needs no second, floating shell.
    fn flatten_overlay(&mut self) {
        // (body origin, overlay origin, size of the unfolded box region).
        const LAYERS: [([usize; 2], [usize; 2], [usize; 2]); 6] = [
            ([0, 0], [32, 0], [32, 16]),   // head -> hat
            ([16, 16], [16, 32], [24, 16]), // body -> jacket
            ([40, 16], [40, 32], [16, 16]), // right arm -> sleeve
            ([32, 48], [48, 48], [16, 16]), // left arm -> sleeve
            ([0, 16], [0, 32], [16, 16]),   // right leg -> trouser
            ([16, 48], [0, 48], [16, 16]),  // left leg -> trouser
        ];
        for (body, over, [w, h]) in LAYERS {
            for y in 0..h {
                for x in 0..w {
                    let o = self.at(over[0] + x, over[1] + y);
                    if o[3] >= 128 {
                        self.0[(body[1] + y) * 64 + body[0] + x] = [o[0], o[1], o[2], 255];
                    }
                }
            }
        }
    }
}

/// Faces of a skin box in [`FACES`] order (+x, -x, +y, -y, +z, -z), for a
/// figure facing +z: +x is its left side, -x its right.
///
/// A box `w` wide, `h` tall, `d` deep is unfolded at `(u, v)` as: top at
/// `(u+d, v)`, bottom at `(u+d+w, v)`, each `w x d`; then a row of `h` with
/// right side `(u, v+d)`, front `(u+d, v+d)`, left side `(u+d+w, v+d)`, back
/// `(u+2d+w, v+d)`.
fn skin_faces([u, v]: [usize; 2], [w, h, d]: [usize; 3]) -> [[usize; 2]; 6] {
    let _ = h;
    [[u + d + w, v + d], [u, v + d], [u + d, v], [u + d + w, v], [u + d, v + d], [u + 2 * d + w, v + d]]
}

/// One box of a figure: where it sits in the figure's own cells (feet at
/// `y = 0`, facing +z), and the skin region its faces come from.
#[derive(Clone, Copy, Debug)]
struct Part {
    figure: usize,
    /// `[x0, y0, z0, x1, y1, z1]`, in cells, in the figure's frame.
    cells: [i32; 6],
    /// The box's size in skin pixels, `[w, h, d]`.
    skin_size: [usize; 3],
    /// Top-left corner of each face's patch on the skin, by face.
    faces: [[usize; 2]; 6],
    /// Rows of the skin's side and front patches to sample per cell of
    /// height (for shortened legs: fewer cells than skin pixels).
    squash: (usize, usize),
}

/// A character to place: skin, where its feet are, and which way it faces.
struct Figure {
    skin: Skin,
    /// The block the figure stands in (its feet at the block's floor).
    block: [i32; 3],
    /// Where in that block, in cells: the figure's centre on x and z.
    centre: [i32; 2],
    /// Quarter turns from facing +z (south), toward -x (west), as Minecraft yaw.
    turns: usize,
    /// Leg length in cells (12 for full size).
    legs: i32,
}

/// The boxes of a classic (4 px arm) player in its own frame, feet at y = 0
/// and centred on x = z = 0, facing +z.
fn figure_parts(index: usize, legs: i32) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut add = |cells: [i32; 6], origin: [usize; 2], size: [usize; 3], squash: (usize, usize)| {
        parts.push(Part { figure: index, cells, skin_size: size, faces: skin_faces(origin, size), squash });
    };
    let full = (12, 12);
    let leg = (12, legs as usize);
    let (hip, shoulder) = (legs, legs + 12);
    // Legs: the figure's right leg is on -x.
    add([-4, 0, -2, 0, hip, 2], [0, 16], [4, 12, 4], leg);
    add([0, 0, -2, 4, hip, 2], [16, 48], [4, 12, 4], leg);
    add([-4, hip, -2, 4, shoulder, 2], [16, 16], [8, 12, 4], full);
    add([-8, hip, -2, -4, shoulder, 2], [40, 16], [4, 12, 4], full);
    add([4, hip, -2, 8, shoulder, 2], [32, 48], [4, 12, 4], full);
    add([-4, shoulder, -4, 4, shoulder + 8, 4], [0, 0], [8, 8, 8], (8, 8));
    parts
}

/// Turns a point of a figure's frame `n` quarter turns about the vertical
/// axis, from facing +z toward -x.
fn turn_xz([x, z]: [i32; 2], n: usize) -> [i32; 2] {
    match n % 4 {
        0 => [x, z],
        1 => [-z, x],
        2 => [-x, -z],
        _ => [z, -x],
    }
}

/// The figure-frame face a world-axis face of a turned figure shows, in
/// [`FACES`] order.
fn figure_face(world_face: usize, turns: usize) -> usize {
    if world_face == 2 || world_face == 3 {
        return world_face;
    }
    // Horizontal faces in turning order: +z, -x, -z, +x.
    const RING: [usize; 4] = [4, 1, 5, 0];
    let i = RING.iter().position(|&f| f == world_face).unwrap();
    RING[(i + 4 - turns % 4) % 4]
}

/// All placed figures' parts, so cells can refer to them by index.
#[derive(Default)]
struct Figures {
    parts: Vec<Part>,
    turns: Vec<usize>,
    /// World-frame cell box of each part, in grid coordinates.
    boxes: Vec<[i32; 6]>,
}

/// Puts the figures into the grid (over air only, so they never cut into
/// blocks) and records their parts for texturing.
fn place_figures(grid: &mut Grid, lo: [i32; 3], figures: &[Figure], materials: &mut Materials) -> Result<Figures, String> {
    let mut out = Figures::default();
    for (fi, f) in figures.iter().enumerate() {
        // The figure's origin in grid cells.
        let origin = [0, 1, 2].map(|a| 1 + (f.block[a] - lo[a]) * N) ;
        let origin = [origin[0] + f.centre[0], origin[1], origin[2] + f.centre[1]];
        for part in figure_parts(fi, f.legs) {
            let c = part.cells;
            let a = turn_xz([c[0], c[2]], f.turns);
            let b = turn_xz([c[3], c[5]], f.turns);
            let bx = [origin[0] + a[0].min(b[0]), origin[1] + c[1], origin[2] + a[1].min(b[1]), origin[0] + a[0].max(b[0]), origin[1] + c[4], origin[2] + a[1].max(b[1])];
            if !grid.fillable([bx[0], bx[1], bx[2]]) || !grid.fillable([bx[3] - 1, bx[4] - 1, bx[5] - 1]) {
                return Err(format!("figure {} at {:?} does not fit inside the box", fi + 1, f.block));
            }
            let m = materials.part(out.parts.len());
            for y in bx[1]..bx[4] {
                for z in bx[2]..bx[5] {
                    for x in bx[0]..bx[3] {
                        if grid.get([x, y, z]) == 0 {
                            grid.set([x, y, z], m);
                        }
                    }
                }
            }
            out.parts.push(part);
            out.turns.push(f.turns);
            out.boxes.push(bx);
        }
    }
    Ok(out)
}

/// The skin texel a cell face of a figure part shows: `(x, y)` on the skin.
fn part_texel(part: &Part, turns: usize, bx: [i32; 6], p: [i32; 3], world_face: usize) -> (usize, usize) {
    let face = figure_face(world_face, turns);
    // The cell in the part's own frame (before turning), from its min corner.
    let w = [bx[3] - bx[0], bx[5] - bx[2]];
    let rel = [p[0] - bx[0], p[2] - bx[2]];
    // Undo the turn: map world-relative (x, z) back to figure-relative.
    let [fx, fz] = match turns % 4 {
        0 => [rel[0], rel[1]],
        1 => [rel[1], w[0] - 1 - rel[0]],
        2 => [w[0] - 1 - rel[0], w[1] - 1 - rel[1]],
        _ => [w[1] - 1 - rel[1], rel[0]],
    };
    let height = part.cells[4] - part.cells[1];
    let [sw, _, sd] = part.skin_size;
    // Cells filled in next to a part when sealing take its material; they
    // show the part's nearest texel.
    let (fx, fz, fy) = (fx.clamp(0, sw as i32 - 1), fz.clamp(0, sd as i32 - 1), (p[1] - bx[1]).clamp(0, height - 1));
    // Skin row for a cell row, counted from the top, squashed if shortened.
    let row = |y: i32| -> usize {
        let from_top = (height - 1 - y) as usize;
        from_top * part.squash.0 / part.squash.1
    };
    let (fx, fz) = (fx as usize, fz as usize);
    let [u, v] = part.faces[face];
    match face {
        // Front (+z): x runs from the figure's right (-x) to left.
        4 => (u + fx, v + row(fy)),
        // Back (-z): seen from behind, x runs left to right.
        5 => (u + sw - 1 - fx, v + row(fy)),
        // Left side (+x): seen from +x, z runs front (+z) to back.
        0 => (u + sd - 1 - fz, v + row(fy)),
        // Right side (-x): z runs back to front.
        1 => (u + fz, v + row(fy)),
        // Top: front edge at the bottom of the patch.
        2 => (u + fx, v + fz),
        // Bottom: front edge at the top of the patch.
        _ => (u + fx, v + sd - 1 - fz),
    }
}

/// The surface: vertex positions in half cells, texture corners as `(paint
/// index, u, v)` in texels, and faces as `(vertex, texture corner)` index
/// lists, counter-clockwise seen from outside. A face is a quad, or a
/// triangle of a fan around a rectangle's centre (see [`surface`]).
#[derive(Default)]
struct Surface {
    vertices: Vec<[i32; 3]>,
    uvs: Vec<(usize, f64, f64)>,
    faces: Vec<Vec<(u32, u32)>>,
    paints: Vec<Paint>,
}

/// Cell faces that can merge: one plane (`face`, and `depth`, the plane's
/// coordinate on the face's axis, in cells), one paint, and one affine
/// texture mapping `uv = c + a * (pa, pb)` from the plane's two axes, in
/// `1/div` texels per cell.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct FaceKey {
    face: usize,
    depth: i32,
    paint: usize,
    a: [i32; 4],
    c: [i64; 2],
}

impl FaceKey {
    /// The face's axis and the plane's two axes, `(n, pa, pb)`, picked so
    /// that `pa x pb = +n`.
    fn axes(&self) -> (usize, usize, usize) {
        let n = FACES[self.face].0.iter().position(|&d| d != 0).unwrap();
        (n, (n + 1) % 3, (n + 2) % 3)
    }

    fn outward(&self) -> bool {
        FACES[self.face].0.iter().sum::<i32>() > 0
    }

    /// The point at plane coordinates `(pa, pb)` cells, in half cells.
    fn point(&self, pa: i32, pb: i32) -> [i32; 3] {
        let (n, ia, ib) = self.axes();
        let mut v = [0; 3];
        (v[n], v[ia], v[ib]) = (2 * self.depth, 2 * pa, 2 * pb);
        v
    }
}

/// How far texture corners are pulled in from a face's edge, in texels, so
/// sampling never strays into the next texel or tile: half an atlas pixel at
/// `--scale 32`, and too little to see.
const UV_INSET: f64 = 1.0 / 64.0;

/// Meshes the grid's outside. Exposed cell faces are merged into the fewest
/// greedy rectangles that each lie in one plane and map onto one stretch of
/// one picture: a block face whose texels all show is one rectangle, not
/// 256. Wherever a rectangle's edge meets other rectangles' corners, those
/// corners become points on the edge, so every edge is shared by exactly two
/// faces (no T-junctions). A rectangle with only its four corners is a quad;
/// one with more is a fan of triangles around its centre.
fn surface(grid: &Grid, materials: &Materials, figures: &Figures, qr: Option<&QrPatch>) -> Surface {
    let mut s = Surface::default();
    // Texture coordinates of cell corners are whole multiples of this part of
    // a texel: a QR module spans `module` cells.
    let div = qr.map_or(1, |q| q.module);
    let mut paint_index: HashMap<Paint, usize> = HashMap::new();
    let mut groups: HashMap<FaceKey, Vec<[i32; 2]>> = HashMap::new();
    for p in grid.points() {
        let m = grid.get(p);
        if m == 0 {
            continue;
        }
        let mat = materials.list[m as usize - 1];
        // Where the cell sits in its block, in sixteenths.
        let local = [0, 1, 2].map(|a| (p[a] - 1).rem_euclid(N) as u8);
        for (face, (d, corners, _)) in FACES.into_iter().enumerate() {
            if grid.get(add(p, d)) != 0 {
                continue;
            }
            let corner = |c: [f32; 3]| c.map(|v| v as u8);
            // The face's paint, and each of its corners' texture coordinate
            // on it, in `1/div` texels.
            let qr_cell = qr.and_then(|q| if face == 3 { q.cell(p) } else { None });
            let (pt, tex): (Paint, [(i32, i32); 4]) = match mat {
                _ if qr_cell.is_some() => {
                    let (dx, dz) = qr_cell.unwrap();
                    // Seen from below with +x to the right, +z is up: u runs
                    // with x, v against z; a module is `div` cells.
                    (Paint::Image(qr.unwrap().image), corners.map(|c| (dx + c[0] as i32, dz + 1 - c[2] as i32)))
                }
                Mat::Block(id, data) => {
                    let tex = corners.map(|c| face_uv(face, [0, 1, 2].map(|a| local[a] + corner(c)[a])));
                    (paint((id, data), face), tex.map(|(u, v)| (u as i32 * div, v as i32 * div)))
                }
                Mat::Part(i) => {
                    let part = &figures.parts[i];
                    let (x, y) = part_texel(part, figures.turns[i], figures.boxes[i], p, face);
                    // One texel, whichever way the face's corners run: the
                    // corners pick its four edges by their order on the face.
                    let unit = corners.map(|c| face_uv(face, corner(c)));
                    let (umin, vmin) = (unit.iter().map(|t| t.0).min().unwrap(), unit.iter().map(|t| t.1).min().unwrap());
                    let tex = unit.map(|(u, v)| ((x + (u - umin) as usize) as i32 * div, (y + (v - vmin) as usize) as i32 * div));
                    (Paint::Image(part.figure), tex)
                }
            };
            let paint = *paint_index.entry(pt).or_insert_with(|| {
                s.paints.push(pt);
                s.paints.len() - 1
            });
            // The mapping as `c + a * (pa, pb)`, from the corners at the
            // cell's four plane offsets.
            let mut key = FaceKey { face, depth: 0, paint, a: [0; 4], c: [0; 2] };
            let (n, ia, ib) = key.axes();
            key.depth = p[n] + i32::from(key.outward());
            let mut at = [[(0, 0); 2]; 2];
            for (k, c) in corners.into_iter().enumerate() {
                let c = corner(c);
                at[c[ia] as usize][c[ib] as usize] = tex[k];
            }
            let o = at[0][0];
            key.a = [at[1][0].0 - o.0, at[0][1].0 - o.0, at[1][0].1 - o.1, at[0][1].1 - o.1];
            let (pa, pb) = (i64::from(p[ia]), i64::from(p[ib]));
            let a = key.a.map(i64::from);
            key.c = [i64::from(o.0) - a[0] * pa - a[1] * pb, i64::from(o.1) - a[2] * pa - a[3] * pb];
            groups.entry(key).or_default().push([p[ia], p[ib]]);
        }
    }

    // Greedy rectangles `[a0, b0, a1, b1)` in each group, in a fixed order so
    // the same model always gives the same file.
    let mut groups: Vec<(FaceKey, Vec<[i32; 2]>)> = groups.into_iter().collect();
    groups.sort_unstable_by_key(|g| g.0);
    let mut rects: Vec<(FaceKey, [i32; 4])> = Vec::new();
    for (key, mut cells) in groups {
        cells.sort_unstable_by_key(|c| (c[1], c[0]));
        let mut free: std::collections::HashSet<[i32; 2]> = cells.iter().copied().collect();
        for c in cells {
            if !free.contains(&c) {
                continue;
            }
            let mut a1 = c[0] + 1;
            while free.contains(&[a1, c[1]]) {
                a1 += 1;
            }
            let mut b1 = c[1] + 1;
            while (c[0]..a1).all(|a| free.contains(&[a, b1])) {
                b1 += 1;
            }
            for b in c[1]..b1 {
                for a in c[0]..a1 {
                    free.remove(&[a, b]);
                }
            }
            rects.push((key, [c[0], c[1], a1, b1]));
        }
    }

    // Every rectangle corner, by the axis-aligned line it lies on: `(axis,
    // the other two coordinates)` to the sorted coordinates along it.
    let mut lines: HashMap<(usize, i32, i32), Vec<i32>> = HashMap::new();
    for (key, r) in &rects {
        for (pa, pb) in [(r[0], r[1]), (r[2], r[1]), (r[2], r[3]), (r[0], r[3])] {
            let v = key.point(pa, pb);
            for ax in 0..3 {
                lines.entry((ax, v[(ax + 1) % 3], v[(ax + 2) % 3])).or_default().push(v[ax]);
            }
        }
    }
    for l in lines.values_mut() {
        l.sort_unstable();
        l.dedup();
    }

    let mut vertex_index: HashMap<[i32; 3], u32> = HashMap::new();
    let mut uv_index: HashMap<(usize, u64, u64), u32> = HashMap::new();
    for (key, r) in rects {
        let (_, ia, ib) = key.axes();
        // The boundary, counter-clockwise about +n: the corners, with every
        // other rectangle's corner on an edge put in between.
        let corners = [(r[0], r[1]), (r[2], r[1]), (r[2], r[3]), (r[0], r[3])].map(|(pa, pb)| key.point(pa, pb));
        let mut ring: Vec<[i32; 3]> = Vec::new();
        for k in 0..4 {
            let (from, to) = (corners[k], corners[(k + 1) % 4]);
            ring.push(from);
            let ax = if from[ia] != to[ia] { ia } else { ib };
            let (lo, hi) = (from[ax].min(to[ax]), from[ax].max(to[ax]));
            if let Some(line) = lines.get(&(ax, from[(ax + 1) % 3], from[(ax + 2) % 3])) {
                let inner = line.iter().copied().filter(|&t| lo < t && t < hi);
                let mut between: Vec<[i32; 3]> = inner
                    .map(|t| {
                        let mut v = from;
                        v[ax] = t;
                        v
                    })
                    .collect();
                if from[ax] > to[ax] {
                    between.reverse();
                }
                ring.extend(between);
            }
        }
        if !key.outward() {
            ring.reverse();
        }
        // Texture coordinates by the rectangle's mapping, in texels. On the
        // boundary they are pulled in by UV_INSET texels.
        let d = f64::from(div);
        let a = key.a.map(f64::from);
        let inset = [UV_INSET * d / a[0].abs().max(a[2].abs()), UV_INSET * d / a[1].abs().max(a[3].abs())];
        let (ca, cb) = (f64::from(r[0] + r[2]) / 2.0, f64::from(r[1] + r[3]) / 2.0);
        let uv_at = |v: [i32; 3], pull: bool| -> (f64, f64) {
            let (mut pa, mut pb) = (f64::from(v[ia]) / 2.0, f64::from(v[ib]) / 2.0);
            if pull {
                pa += inset[0] * (ca - pa).signum() * f64::from(u8::from(pa == f64::from(r[0]) || pa == f64::from(r[2])));
                pb += inset[1] * (cb - pb).signum() * f64::from(u8::from(pb == f64::from(r[1]) || pb == f64::from(r[3])));
            }
            ((key.c[0] as f64 + a[0] * pa + a[1] * pb) / d, (key.c[1] as f64 + a[2] * pa + a[3] * pb) / d)
        };
        let mut index = |v: [i32; 3], uv: (f64, f64)| -> (u32, u32) {
            let vi = *vertex_index.entry(v).or_insert_with(|| {
                s.vertices.push(v);
                s.vertices.len() as u32 - 1
            });
            let ti = *uv_index.entry((key.paint, uv.0.to_bits(), uv.1.to_bits())).or_insert_with(|| {
                s.uvs.push((key.paint, uv.0, uv.1));
                s.uvs.len() as u32 - 1
            });
            (vi, ti)
        };
        let ring: Vec<(u32, u32)> = ring.into_iter().map(|v| index(v, uv_at(v, true))).collect();
        if ring.len() == 4 {
            s.faces.push(ring);
        } else {
            let centre = key.point(0, 0);
            let centre = {
                let mut v = centre;
                (v[ia], v[ib]) = (r[0] + r[2], r[1] + r[3]);
                v
            };
            let c = index(centre, uv_at(centre, false));
            for k in 0..ring.len() {
                s.faces.push(vec![c, ring[k], ring[(k + 1) % ring.len()]]);
            }
        }
    }
    s
}

/// The print atlas: each block paint's 16x16 tile and each figure's 64x64
/// skin, enlarged `scale` times with nearest-neighbour, opaque, brightened by
/// `gain`. Tiles go in a square-ish grid, skins in a row below it. Returns the
/// RGBA pixels, width, height, and each paint's top-left pixel.
struct PrintAtlas {
    rgba: Vec<u8>,
    w: usize,
    h: usize,
    origins: Vec<[usize; 2]>,
}

/// An extra picture for the atlas, in texels: `w` x `h` sRGB.
struct Image {
    w: usize,
    h: usize,
    rgb: Vec<[u8; 3]>,
}

impl Image {
    fn of_skin(skin: &Skin) -> Image {
        Image { w: 64, h: 64, rgb: skin.0.iter().map(|p| [p[0], p[1], p[2]]).collect() }
    }
}

fn print_atlas(paints: &[Paint], images: &[Image], scale: usize, gain: f32) -> PrintAtlas {
    let src_px = atlas::TILE_PX as usize;
    let tile = src_px * scale;
    let tiles = paints.iter().filter(|p| matches!(p, Paint::Tile(..))).count();
    let cols = (tiles as f64).sqrt().ceil().max(1.0) as usize;
    let rows = tiles.div_ceil(cols);
    // Images used, in a row below the tiles.
    let used: Vec<usize> = paints.iter().filter_map(|p| if let Paint::Image(n) = p { Some(*n) } else { None }).collect();
    let row_w: usize = used.iter().map(|&n| images[n].w * scale).sum();
    let row_h = used.iter().map(|&n| images[n].h * scale).max().unwrap_or(0);
    let (w, h) = ((cols * tile).max(row_w), rows * tile + row_h);
    let mut out = vec![0u8; w * h * 4];
    let mut origins = vec![[0, 0]; paints.len()];
    let (mut ti, mut ix) = (0, 0);
    for (i, p) in paints.iter().enumerate() {
        match p {
            Paint::Tile(..) => {
                origins[i] = [(ti % cols) * tile, (ti / cols) * tile];
                ti += 1;
            }
            Paint::Image(n) => {
                origins[i] = [ix, rows * tile];
                ix += images[*n].w * scale;
            }
        }
    }
    let mut put = |ox: usize, oy: usize, x: usize, y: usize, rgb: [f32; 3]| {
        let px = [0, 1, 2].map(|c| (rgb[c] * gain).round().clamp(0.0, 255.0) as u8);
        for yy in 0..scale {
            for xx in 0..scale {
                let o = ((oy + y * scale + yy) * w + ox + x * scale + xx) * 4;
                out[o..o + 4].copy_from_slice(&[px[0], px[1], px[2], 255]);
            }
        }
    };
    for (i, p) in paints.iter().enumerate() {
        let [ox, oy] = origins[i];
        let (t, color) = match *p {
            Paint::Tile(t, color) => (t, color),
            Paint::Image(n) => {
                // Transparent texels of a skin are never shown on a body box
                // (the overlay was flattened), so their colour does not matter.
                let im = &images[n];
                for y in 0..im.h {
                    for x in 0..im.w {
                        put(ox, oy, x, y, im.rgb[y * im.w + x].map(f32::from));
                    }
                }
                continue;
            }
        };
        let (sx, sy) = ((t as usize % atlas::COLS as usize) * src_px, (t as usize / atlas::COLS as usize) * src_px);
        let texel = |x: usize, y: usize| -> [u8; 4] {
            let o = ((sy + y) * atlas::WIDTH as usize + sx + x) * 4;
            atlas::RGBA[o..o + 4].try_into().unwrap()
        };
        // See-through texels (leaf gaps, glass) take the tile's average
        // opaque colour, a little darker, so the print shows depth there.
        let solid: Vec<[u8; 4]> = (0..src_px * src_px).map(|k| texel(k % src_px, k / src_px)).filter(|p| p[3] >= 128).collect();
        let fill = if solid.is_empty() {
            [128.0; 3]
        } else {
            [0, 1, 2].map(|c| solid.iter().map(|p| p[c] as f32).sum::<f32>() / solid.len() as f32 * 0.7)
        };
        for y in 0..src_px {
            for x in 0..src_px {
                let p = texel(x, y);
                let rgb: [f32; 3] = if p[3] >= 128 || (p[3] > 0 && solid.is_empty()) {
                    [p[0], p[1], p[2]].map(f32::from)
                } else {
                    fill
                };
                put(ox, oy, x, y, [0, 1, 2].map(|c| rgb[c] * color[c] as f32 / 255.0));
            }
        }
    }
    PrintAtlas { rgba: out, w, h, origins }
}

fn png(rgba: &[u8], w: usize, h: usize) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let mut enc = png::Encoder::new(&mut bytes, w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(rgba).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(bytes)
}

fn obj(s: &Surface, mm_per_cell: f32, atlas: &PrintAtlas, scale: usize) -> String {
    let mut o = String::new();
    // Shift so the model's lowest corner sits at the origin; say in the header
    // where that corner was in the export box, so the pieces of a split can be
    // put back together (scripts/print_open.py does).
    // Vertices are in half cells.
    let mm_per_half = mm_per_cell / 2.0;
    let min = [0, 1, 2].map(|a| s.vertices.iter().map(|v| v[a]).min().unwrap_or(0));
    let [ox, oy, oz] = min.map(|v| (v - 2) as f32 * mm_per_half);
    o += "# MemCraft print export. Units: millimetres.\n";
    writeln!(o, "# offset_mm {ox:.4} {oy:.4} {oz:.4}").unwrap();
    o += "mtllib model.mtl\no memcraft\n";
    for v in &s.vertices {
        let [x, y, z] = [0, 1, 2].map(|a| (v[a] - min[a]) as f32 * mm_per_half);
        writeln!(o, "v {x:.4} {y:.4} {z:.4}").unwrap();
    }
    for &uv in &s.uvs {
        let (u, v) = atlas_uv(uv, atlas, scale);
        writeln!(o, "vt {u:.7} {v:.7}").unwrap();
    }
    o += "usemtl atlas\ns off\n";
    for f in &s.faces {
        o += "f";
        for (v, t) in f {
            write!(o, " {}/{}", v + 1, t + 1).unwrap();
        }
        o += "\n";
    }
    o
}

/// A texture corner `(paint, u, v)` in texels as atlas coordinates, `(0, 0)`
/// at the image's lower left as both OBJ and 3MF have it.
fn atlas_uv((pi, u, v): (usize, f64, f64), atlas: &PrintAtlas, scale: usize) -> (f64, f64) {
    let [ox, oy] = atlas.origins[pi].map(|c| c as f64);
    let (px, py) = (ox + u * scale as f64, oy + v * scale as f64);
    (px / atlas.w as f64, 1.0 - py / atlas.h as f64)
}

/// The same surface as a 3MF package (the 3MF Consortium's format, with its
/// Materials extension for the texture): one mesh object in millimetres,
/// z up as 3MF's build platform has it, every triangle textured from the
/// atlas with nearest-neighbour filtering. Quads become two triangles.
fn threemf(s: &Surface, mm_per_cell: f32, atlas: &PrintAtlas, scale: usize, png: &[u8]) -> Result<Vec<u8>, String> {
    // OBJ's (x, y up, z) to 3MF's (x, -z, y up): a rotation, so triangles
    // keep their winding. Then shifted to sit on the platform at the origin.
    let turned: Vec<[i32; 3]> = s.vertices.iter().map(|v| [v[0], -v[2], v[1]]).collect();
    let min = [0, 1, 2].map(|a| turned.iter().map(|v| v[a]).min().unwrap_or(0));
    let mm_per_half = f64::from(mm_per_cell) / 2.0;
    let mut m = String::new();
    m += "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";
    m += "<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\" xmlns:m=\"http://schemas.microsoft.com/3dmanufacturing/material/2015/02\">\n";
    m += " <metadata name=\"Title\">MemCraft print export</metadata>\n <resources>\n";
    m += "  <m:texture2d id=\"1\" path=\"/3D/Textures/atlas.png\" contenttype=\"image/png\" tilestyleu=\"clamp\" tilestylev=\"clamp\" filter=\"nearest\"/>\n";
    m += "  <m:texture2dgroup id=\"2\" texid=\"1\">\n";
    for &uv in &s.uvs {
        let (u, v) = atlas_uv(uv, atlas, scale);
        writeln!(m, "   <m:tex2coord u=\"{u:.7}\" v=\"{v:.7}\"/>").unwrap();
    }
    m += "  </m:texture2dgroup>\n  <object id=\"3\" type=\"model\" name=\"memcraft\" pid=\"2\" pindex=\"0\">\n   <mesh>\n    <vertices>\n";
    for v in &turned {
        let [x, y, z] = [0, 1, 2].map(|a| f64::from(v[a] - min[a]) * mm_per_half);
        writeln!(m, "     <vertex x=\"{x:.4}\" y=\"{y:.4}\" z=\"{z:.4}\"/>").unwrap();
    }
    m += "    </vertices>\n    <triangles>\n";
    for f in &s.faces {
        for k in 1..f.len() - 1 {
            let [a, b, c] = [f[0], f[k], f[k + 1]];
            writeln!(m, "     <triangle v1=\"{}\" v2=\"{}\" v3=\"{}\" pid=\"2\" p1=\"{}\" p2=\"{}\" p3=\"{}\"/>", a.0, b.0, c.0, a.1, b.1, c.1).unwrap();
        }
    }
    m += "    </triangles>\n   </mesh>\n  </object>\n </resources>\n <build>\n  <item objectid=\"3\"/>\n </build>\n</model>\n";

    const TYPES: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/><Default Extension=\"png\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodeltexture\"/></Types>\n";
    const RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/></Relationships>\n";
    const MODEL_RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Target=\"/3D/Textures/atlas.png\" Id=\"rel1\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dtexture\"/></Relationships>\n";
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let deflate = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let parts: [(&str, &[u8]); 5] = [
        ("[Content_Types].xml", TYPES.as_bytes()),
        ("_rels/.rels", RELS.as_bytes()),
        ("3D/3dmodel.model", m.as_bytes()),
        ("3D/_rels/3dmodel.model.rels", MODEL_RELS.as_bytes()),
        ("3D/Textures/atlas.png", png),
    ];
    for (name, bytes) in parts {
        zip.start_file(name, deflate).map_err(|e| e.to_string())?;
        zip.write_all(bytes).map_err(|e| e.to_string())?;
    }
    Ok(zip.finish().map_err(|e| e.to_string())?.into_inner())
}

const MTL: &str = "newmtl atlas\nKa 1.000 1.000 1.000\nKd 1.000 1.000 1.000\nKs 0.000 0.000 0.000\nNs 0\nd 1.0\nillum 1\nmap_Kd atlas.png\n";

/// A finished piece: its cells, ready to mesh.
struct Piece {
    name: &'static str,
    grid: Grid,
    /// Sizes of loose bits dropped from it, in cells.
    removed: Vec<usize>,
}

/// The whole model, made printable: blocks, figures, sealed, pockets filled,
/// one piece.
fn build(world: &World, opts: &Options, min_px: u8, materials: &mut Materials) -> Result<(Grid, Figures, String), String> {
    let (lo, hi) = (opts.lo, opts.hi);
    let mut grid = fill(world, lo, hi, min_px, materials);
    let solid = grid.cells.iter().filter(|&&c| c != 0).count();
    if solid == 0 {
        return Err("the box holds nothing printable".into());
    }
    let figures = place_figures(&mut grid, lo, &opts.figures, materials)?;
    let sealed = seal(&mut grid);
    let pockets = fill_pockets(&mut grid);
    let resealed = seal(&mut grid);
    let removed = keep_largest(&mut grid);
    let mut r = String::new();
    writeln!(r, "cells: {solid} filled from blocks, {} added to seal edge/corner contacts, {pockets} in enclosed pockets", sealed + resealed).unwrap();
    writeln!(r, "{}", describe_removed(&removed)).unwrap();
    Ok((grid, figures, r))
}

fn describe_removed(removed: &[usize]) -> String {
    if removed.is_empty() {
        return "pieces: one".into();
    }
    let shown: Vec<String> = removed.iter().take(8).map(|n| n.to_string()).collect();
    format!("pieces: kept the largest, removed {} loose piece(s) of {} cells{}", removed.len(), shown.join(", "), if removed.len() > 8 { ", ..." } else { "" })
}

/// Where a peg goes on the cut, and its size, in grid cells.
#[derive(Debug, PartialEq)]
struct Peg {
    /// The socket's min corner on x and z (the peg sits `clearance` inside).
    at: [i32; 2],
    /// First row above the cut.
    row: i32,
    peg: i32,
    height: i32,
    clearance: i32,
}

/// Cuts `grid` into the rows below `row` and the rows from `row` up, each
/// sealed again and kept to one piece, joined by a square peg standing on the
/// lower piece and a socket in the upper one. The peg goes where both pieces
/// are solid enough around it, as near the middle of their overlap as it can.
fn split(grid: &Grid, row: i32, cell_mm: f32, wall: i32) -> Result<(Piece, Piece, Peg), String> {
    let mut lower = grid.clone();
    let mut upper = grid.clone();
    for p in grid.points() {
        let i = grid.index(p);
        if p[1] >= row { lower.cells[i] = 0 } else { upper.cells[i] = 0 }
    }
    lower.rows = 1..row;
    upper.rows = row..grid.size[1] - 1;
    seal(&mut lower);
    seal(&mut upper);
    let lower_removed = keep_largest(&mut lower);
    let upper_removed = keep_largest(&mut upper);

    // About 4 mm square and tall, with a fifth of a millimetre of play.
    let peg = (4.0 / cell_mm).round().max(2.0) as i32;
    let clearance = (0.2 / cell_mm).round().max(1.0) as i32;
    let (socket, depth) = (peg + 2 * clearance, peg + clearance);
    let need = socket + 2 * wall;
    let [sx, _, sz] = grid.size;
    // Where a peg could stand: solid at the top of the lower piece, and solid
    // above the cut for the socket's depth plus a wall.
    let ok = |x: i32, z: i32| lower.get([x, row - 1, z]) != 0 && (row..row + depth + wall).all(|y| upper.get([x, y, z]) != 0);
    let mut sum = vec![0i32; ((sx + 1) * (sz + 1)) as usize];
    let at = |x: i32, z: i32| (z * (sx + 1) + x) as usize;
    let (mut cx, mut cz, mut n) = (0i64, 0i64, 0i64);
    for z in 0..sz {
        for x in 0..sx {
            let v = ok(x, z) as i32;
            if v == 1 {
                (cx, cz, n) = (cx + x as i64, cz + z as i64, n + 1);
            }
            sum[at(x + 1, z + 1)] = v + sum[at(x, z + 1)] + sum[at(x + 1, z)] - sum[at(x, z)];
        }
    }
    let mut best: Option<([i32; 2], i64)> = None;
    if n > 0 {
        let (mx, mz) = (cx / n, cz / n);
        for z in 0..=sz - need {
            for x in 0..=sx - need {
                let count = sum[at(x + need, z + need)] - sum[at(x, z + need)] - sum[at(x + need, z)] + sum[at(x, z)];
                if count != need * need {
                    continue;
                }
                let c = [x + wall, z + wall];
                let d = (c[0] as i64 + socket as i64 / 2 - mx).pow(2) + (c[1] as i64 + socket as i64 / 2 - mz).pow(2);
                if best.is_none_or(|(_, bd)| d < bd) {
                    best = Some((c, d));
                }
            }
        }
    }
    let Some((at_xz, _)) = best else {
        return Err("no room for a peg where the pieces meet; try another --split-y".into());
    };
    let peg_info = Peg { at: at_xz, row, peg, height: peg, clearance };
    for y in row..row + depth {
        for z in at_xz[1]..at_xz[1] + socket {
            for x in at_xz[0]..at_xz[0] + socket {
                upper.set([x, y, z], 0);
            }
        }
    }
    for y in row..row + peg {
        for z in at_xz[1] + clearance..at_xz[1] + clearance + peg {
            for x in at_xz[0] + clearance..at_xz[0] + clearance + peg {
                let below = lower.get([x, row - 1, z]);
                lower.set([x, y, z], below);
            }
        }
    }
    Ok((Piece { name: "lower", grid: lower, removed: lower_removed }, Piece { name: "upper", grid: upper, removed: upper_removed }, peg_info))
}

/// Meshes a piece and writes its zip; returns its report lines.
fn write_piece(piece: &Piece, materials: &Materials, figures: &Figures, opts: &Options, path: &std::path::Path) -> Result<String, String> {
    let mut images: Vec<Image> = opts.figures.iter().map(|f| Image::of_skin(&f.skin)).collect();
    // The QR code goes on the bottom of the piece that has the model's floor.
    let qr = match &opts.qr {
        Some(text) if piece.grid.rows.start == 1 => Some(QrPatch::place(&piece.grid, text, images.len(), opts.mm_per_block / N as f32, opts.qr_size)?),
        _ => None,
    };
    if let Some(q) = &qr {
        images.push(q.image());
    }
    let s = surface(&piece.grid, materials, figures, qr.as_ref());
    let atlas = print_atlas(&s.paints, &images, opts.scale, opts.gain);
    let mm_per_cell = opts.mm_per_block / N as f32;
    let obj = obj(&s, mm_per_cell, &atlas, opts.scale);
    let png = png(&atlas.rgba, atlas.w, atlas.h)?;

    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, bytes) in [("model.obj", obj.as_bytes()), ("model.mtl", MTL.as_bytes()), ("atlas.png", &png[..])] {
        zip.start_file(name, options).map_err(|e| e.to_string())?;
        zip.write_all(bytes).map_err(|e| e.to_string())?;
    }
    let bytes = zip.finish().map_err(|e| e.to_string())?.into_inner();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    let mf_path = path.with_extension("3mf");
    let mf = threemf(&s, mm_per_cell, &atlas, opts.scale, &png)?;
    std::fs::write(&mf_path, &mf).map_err(|e| format!("{}: {e}", mf_path.display()))?;

    let extent = [0, 1, 2].map(|a| {
        let (min, max) = s.vertices.iter().fold((i32::MAX, i32::MIN), |(lo, hi), v| (lo.min(v[a]), hi.max(v[a])));
        (max - min) as f32 * mm_per_cell / 2.0
    });
    let volume = piece.grid.cells.iter().filter(|&&c| c != 0).count() as f32 * mm_per_cell.powi(3) / 1000.0;
    let mut r = String::new();
    writeln!(r, "[{}] {}", piece.name, describe_removed(&piece.removed)).unwrap();
    let quads = s.faces.iter().filter(|f| f.len() == 4).count();
    writeln!(r, "[{}] mesh: {} faces ({quads} quads, {} triangles), {} vertices; atlas {} x {} px ({} block textures, {} skins)", piece.name, s.faces.len(), s.faces.len() - quads, s.vertices.len(), atlas.w, atlas.h,
        s.paints.iter().filter(|p| matches!(p, Paint::Tile(..))).count(), s.paints.iter().filter(|p| matches!(p, Paint::Image(_))).count()).unwrap();
    if let Some(q) = &qr {
        let cell_mm = opts.mm_per_block / N as f32;
        writeln!(r, "[{}] QR code on the bottom: {:?}, {} x {} modules of {:.1} mm, {:.1} mm square with its quiet zone", piece.name, q.text, q.size, q.size,
            q.module as f32 * cell_mm, (q.size + 2 * QUIET) as f32 * q.module as f32 * cell_mm).unwrap();
    }
    let min_cells = (MIN_WALL_MM / mm_per_cell).ceil() as i32;
    let mut thin: Vec<(u16, usize)> = thin_cells(&piece.grid, min_cells).into_iter().collect();
    thin.sort_by_key(|&(m, n)| (std::cmp::Reverse(n), m));
    if thin.is_empty() {
        writeln!(r, "[{}] walls: none under {MIN_WALL_MM} mm", piece.name).unwrap();
    } else {
        let list: Vec<String> = thin.iter().map(|&(m, n)| format!("{:?} {n}", materials.list[m as usize - 1])).collect();
        writeln!(r, "[{}] walls under {MIN_WALL_MM} mm, in cells: {}", piece.name, list.join(", ")).unwrap();
    }
    writeln!(r, "[{}] size: {:.1} x {:.1} x {:.1} mm (x, y up, z), volume {volume:.0} cm3", piece.name, extent[0], extent[1], extent[2]).unwrap();
    writeln!(r, "[{}] wrote {} ({:.1} MB) and {} ({:.1} MB)", piece.name, path.display(), bytes.len() as f64 / 1e6, mf_path.display(), mf.len() as f64 / 1e6).unwrap();
    Ok(r)
}

/// Solid cells thinner than `min` cells along some axis: the run of solid
/// cells through them along x, y or z is shorter than `min`. These are the
/// walls under the shop's minimum. Returns them by material.
fn thin_cells(grid: &Grid, min: i32) -> HashMap<u16, usize> {
    let mut thin = vec![false; grid.cells.len()];
    for axis in 0..3 {
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        for a in 0..grid.size[u] {
            for b in 0..grid.size[v] {
                let at = |t: i32| {
                    let mut p = [0; 3];
                    (p[axis], p[u], p[v]) = (t, a, b);
                    p
                };
                let mut t = 0;
                while t < grid.size[axis] {
                    if grid.get(at(t)) == 0 {
                        t += 1;
                        continue;
                    }
                    let start = t;
                    while t < grid.size[axis] && grid.get(at(t)) != 0 {
                        t += 1;
                    }
                    if t - start < min {
                        (start..t).for_each(|s| thin[grid.index(at(s))] = true);
                    }
                }
            }
        }
    }
    let mut by_material = HashMap::new();
    for (i, _) in thin.iter().enumerate().filter(|(_, t)| **t) {
        *by_material.entry(grid.cells[i]).or_insert(0) += 1;
    }
    by_material
}

/// `out.zip` with `-name` before the extension.
fn piece_path(out: &std::path::Path, name: &str) -> PathBuf {
    let stem = out.file_stem().and_then(|s| s.to_str()).unwrap_or("print");
    out.with_file_name(format!("{stem}-{name}.zip"))
}

fn export(world: &World, opts: &Options) -> Result<String, String> {
    let (lo, hi) = (opts.lo, opts.hi);
    let mut materials = Materials::default();
    // The thinnest part the shop takes, in sixteenths at this scale.
    let cell_mm = opts.mm_per_block / N as f32;
    let min_px = (MIN_WALL_MM / cell_mm).ceil() as u8;
    let (grid, figures, built) = build(world, opts, min_px, &mut materials)?;

    let mut r = String::new();
    writeln!(r, "box {lo:?}..={hi:?}: {} x {} x {} blocks (x, y, z) at {} mm per block; fences thickened to {min_px} px", hi[0] - lo[0] + 1, hi[1] - lo[1] + 1, hi[2] - lo[2] + 1, opts.mm_per_block).unwrap();
    let mut counts: HashMap<(u8, u8), usize> = HashMap::new();
    for x in lo[0]..=hi[0] {
        for y in lo[1]..=hi[1] {
            for z in lo[2]..=hi[2] {
                let b = world.block(x, y, z);
                if b.0 != 0 {
                    *counts.entry(b).or_default() += 1;
                }
            }
        }
    }
    let mut counts: Vec<_> = counts.into_iter().collect();
    counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let skipped: Vec<String> = counts.iter().filter(|(b, _)| matches!(look(b.0, b.1).shape, Shape::Cross)).map(|(b, n)| format!("{}:{} x{n}", b.0, b.1)).collect();
    let listed: Vec<String> = counts.iter().take(12).map(|(b, n)| format!("{}:{} x{n}", b.0, b.1)).collect();
    writeln!(r, "blocks (id:data x count): {}{}", listed.join(", "), if counts.len() > 12 { ", ..." } else { "" }).unwrap();
    if !skipped.is_empty() {
        writeln!(r, "left out (flat sprites): {}", skipped.join(", ")).unwrap();
    }
    for f in &opts.figures {
        writeln!(r, "figure at {:?} facing {}, {} cells tall", f.block, ["south", "west", "north", "east"][f.turns % 4], f.legs + 20).unwrap();
    }
    r += &built;

    match opts.split {
        None => r += &write_piece(&Piece { name: "whole", grid, removed: vec![] }, &materials, &figures, opts, &opts.out)?,
        Some(y) => {
            let (lower, upper, peg) = split(&grid, 1 + (y - lo[1]) * N, cell_mm, min_px as i32)?;
            writeln!(r, "split below y={y}: peg {:.1} mm square and tall, socket {:.1} mm with {:.2} mm play per side", peg.peg as f32 * cell_mm, (peg.peg + 2 * peg.clearance) as f32 * cell_mm, peg.clearance as f32 * cell_mm).unwrap();
            for piece in [lower, upper] {
                r += &write_piece(&piece, &materials, &figures, opts, &piece_path(&opts.out, piece.name))?;
            }
        }
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid_of(cells: &[[i32; 3]], inner: [i32; 3]) -> Grid {
        let mut g = Grid::new(inner);
        for &c in cells {
            g.set(add(c, [1, 1, 1]), 1);
        }
        g
    }

    fn filled(g: &Grid) -> usize {
        g.cells.iter().filter(|&&c| c != 0).count()
    }

    #[test]
    fn thickening_grows_thin_boxes_about_their_centre_inside_the_block() {
        // A rail running north: 2 wide, 3 tall, full length.
        assert_eq!(thicken([7, 6, 0, 9, 9, 16], 4), [6, 6, 0, 10, 10, 16]);
        // Against the block's edge it shifts inwards rather than leave it.
        assert_eq!(thicken([0, 0, 0, 1, 16, 16], 4), [0, 0, 0, 4, 16, 16]);
        assert_eq!(thicken([15, 0, 0, 16, 16, 16], 4), [12, 0, 0, 16, 16, 16]);
        // Thick enough already: unchanged.
        assert_eq!(thicken([6, 0, 6, 10, 16, 10], 4), [6, 0, 6, 10, 16, 10]);
    }

    #[test]
    fn a_turned_figure_shows_its_front_the_way_it_faces() {
        // Facing +z, the +z face is the front; facing west (-x), it is -x.
        assert_eq!(figure_face(4, 0), 4);
        assert_eq!(figure_face(1, 1), 4);
        assert_eq!(figure_face(5, 2), 4);
        assert_eq!(figure_face(0, 3), 4);
        assert_eq!(figure_face(2, 1), 2, "tops stay tops");
        // Turning a quarter moves +z (in front) to -x, as Minecraft yaw does.
        assert_eq!(turn_xz([0, 1], 1), [-1, 0]);
    }

    #[test]
    fn figure_faces_sample_the_matching_skin_patches() {
        let parts = figure_parts(0, 12);
        let head = parts[5];
        let bx = [0, 0, 0, 8, 8, 8];
        // The front face's top-left texel as seen from the front is the
        // figure's right (-x), top row: the head's front patch at (8, 8).
        assert_eq!(part_texel(&head, 0, bx, [0, 7, 7], 4), (8, 8));
        assert_eq!(part_texel(&head, 0, bx, [7, 0, 7], 4), (15, 15));
        // The back, seen from behind, starts at the figure's left (+x).
        assert_eq!(part_texel(&head, 0, bx, [7, 7, 0], 5), (24, 8));
        // Shortened legs (8 cells) still span the skin's 12 rows.
        let leg = figure_parts(0, 8)[0];
        let bx = [0, 0, 0, 4, 8, 4];
        assert_eq!(part_texel(&leg, 0, bx, [0, 7, 3], 4).1, 20);
        assert_eq!(part_texel(&leg, 0, bx, [0, 0, 3], 4).1, 20 + 10);
    }

    #[test]
    fn overlay_texels_are_painted_onto_the_body() {
        let mut px = vec![[0, 0, 0, 0]; 64 * 64];
        px[8 * 64 + 8] = [1, 1, 1, 255]; // head front
        px[8 * 64 + 40] = [9, 9, 9, 255]; // hat front, opaque
        px[8 * 64 + 9] = [2, 2, 2, 255];
        let mut skin = Skin(px);
        skin.flatten_overlay();
        assert_eq!(skin.at(8, 8), [9, 9, 9, 255]);
        assert_eq!(skin.at(9, 8), [2, 2, 2, 255], "a transparent hat texel leaves the face");
    }

    #[test]
    fn a_split_gives_two_closed_pieces_joined_by_a_peg() {
        let world = World::open_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../worlds/My World")).unwrap();
        let mut materials = Materials::default();
        // A slice of the tree trunk (solid logs from y = 70 up).
        let mut grid = fill(&world, [63, 72, 97], [67, 76, 101], 4, &mut materials);
        seal(&mut grid);
        fill_pockets(&mut grid);
        keep_largest(&mut grid);
        let (lower, upper, peg) = split(&grid, 1 + 2 * N, 0.5, 4).unwrap();
        for piece in [&lower, &upper] {
            let s = surface(&piece.grid, &materials, &Figures::default(), None);
            assert!(!s.faces.is_empty());
            assert_closed(&s);
        }
        // The peg stands above the cut on the lower piece, inside the socket
        // cut into the upper one, with play on every side.
        let c = [peg.at[0] + peg.clearance, peg.row, peg.at[1] + peg.clearance];
        assert_ne!(lower.grid.get(c), 0);
        assert_eq!(upper.grid.get(c), 0);
        assert_eq!(upper.grid.get([peg.at[0], peg.row, peg.at[1]]), 0, "clearance around the peg");
        assert_eq!(lower.grid.get([peg.at[0], peg.row, peg.at[1]]), 0);
    }

    #[test]
    fn the_qr_code_takes_the_largest_centred_square_of_the_bottom() {
        // A solid 40x40-cell slab, 2 cells thick, at 1 mm per cell.
        let cells: Vec<[i32; 3]> = (0..40 * 40 * 2).map(|i| [i % 40, i / 1600, i / 40 % 40]).collect();
        let g = grid_of(&cells, [40, 2, 40]);
        let q = QrPatch::place(&g, "https://j15r.com/memcraft", 0, 1.0, 1.0).unwrap();
        assert_eq!(q.size, 25, "version 2 is the smallest that holds the URL");
        assert_eq!(q.module, 1, "33 modules with the quiet zone fit once in 40 cells");
        // Centred: the picture starts 3 cells in (40 - 33 = 7, floored half).
        assert_eq!(q.texel([1 + 3, 1, 1 + 3 + 32]), Some((0, 0)));
        assert_eq!(q.texel([1 + 3 + 32, 1, 1 + 3]), Some((32, 32)));
        assert_eq!(q.texel([1 + 2, 1, 1 + 10]), None, "outside the picture");
        assert_eq!(q.texel([1 + 10, 2, 1 + 10]), None, "only the bottom row");
        // At 0.5 mm per cell a 1 mm module needs 2 cells, 66 in all: refused
        // rather than printed too small to read.
        assert!(QrPatch::place(&g, "https://j15r.com/memcraft", 0, 0.5, 1.0).is_err());
    }

    #[test]
    fn the_qr_size_is_a_fraction_of_the_bottom_rounded_to_whole_cells() {
        // A 200x200-cell slab: 33 modules fit 6 cells each at full size.
        let cells: Vec<[i32; 3]> = (0..200 * 200 * 2).map(|i| [i % 200, i / 40000, i / 200 % 200]).collect();
        let g = grid_of(&cells, [200, 2, 200]);
        let url = "https://j15r.com/memcraft";
        assert_eq!(QrPatch::place(&g, url, 0, 0.5, 1.0).unwrap().module, 6);
        // Half of 200 is 100 cells, 3.03 per module: 3, 99 cells, centred on
        // the slab's cells 1..=200 (the grid pads it by one).
        let q = QrPatch::place(&g, url, 0, 0.5, 0.5).unwrap();
        assert_eq!(q.module, 3);
        assert_eq!(q.origin, [51, 51 + 99 - 1]);
        // Too small to reach 1 mm modules: the smallest readable size instead.
        assert_eq!(QrPatch::place(&g, url, 0, 0.5, 0.05).unwrap().module, 2);
    }

    #[test]
    fn only_face_connected_fillings_are_well_composed() {
        assert!(well_composed(0) && well_composed(255));
        assert!(well_composed(0b0000_0011), "two cells sharing a face");
        assert!(!well_composed(0b0000_1001), "two cells sharing only an edge");
        assert!(!well_composed(0b1000_0001), "two cells sharing only a corner");
        assert!(!well_composed(!0b1000_0001), "an empty pair sharing only a corner");
    }

    #[test]
    fn sealing_fills_edge_contacts_and_leaves_faces_alone() {
        let mut g = grid_of(&[[0, 0, 0], [1, 0, 0]], [3, 3, 3]);
        assert_eq!(seal(&mut g), 0);
        let mut g = grid_of(&[[0, 0, 0], [1, 1, 0]], [3, 3, 3]);
        assert!(seal(&mut g) > 0);
        assert!(g.cells.iter().all(|&c| c == 0 || c == 1));
        for p in g.points().collect::<Vec<_>>() {
            assert!(p.iter().all(|&v| v > 0) || g.get(p) == 0, "padding stays empty");
        }
    }

    #[test]
    fn pockets_are_filled_and_loose_pieces_dropped() {
        // A hollow 3x3x3 shell and a loose cell beside it.
        let mut cells: Vec<[i32; 3]> = (0..27).map(|i| [i % 3, i / 3 % 3, i / 9]).filter(|&p| p != [1, 1, 1]).collect();
        cells.push([5, 0, 0]);
        let mut g = grid_of(&cells, [6, 3, 3]);
        assert_eq!(fill_pockets(&mut g), 1);
        assert_eq!(keep_largest(&mut g), vec![1]);
        assert_eq!(filled(&g), 27);
    }

    /// Every edge of the surface is shared by exactly two faces, once in each
    /// direction: the mesh is closed, consistently wound and has no
    /// T-junctions.
    fn assert_closed(s: &Surface) {
        let mut edges: HashMap<(u32, u32), i32> = HashMap::new();
        for f in &s.faces {
            for k in 0..f.len() {
                let (a, b) = (f[k].0, f[(k + 1) % f.len()].0);
                *edges.entry((a, b)).or_default() += 1;
            }
        }
        for (&(a, b), &n) in &edges {
            assert_eq!(n, 1, "edge {a}-{b} used {n} times the same way");
            assert_eq!(edges.get(&(b, a)), Some(&1), "edge {a}-{b} has no opposite");
        }
    }

    #[test]
    fn the_sample_world_exports_as_one_closed_surface() {
        let world = World::open_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../worlds/My World")).unwrap();
        let mut materials = Materials::default();
        let mut grid = fill(&world, [59, 69, 94], [62, 80, 97], 4, &mut materials);
        seal(&mut grid);
        fill_pockets(&mut grid);
        seal(&mut grid);
        keep_largest(&mut grid);
        let s = surface(&grid, &materials, &Figures::default(), None);
        assert!(!s.faces.is_empty());
        assert_closed(&s);
        // Outward winding: the signed volume (in half cells, so 8 per cell)
        // is positive and matches the cells exactly.
        assert_eq!(signed_volume6(&s), 6 * 8 * filled(&grid) as i64);
        // Merging: far fewer faces than exposed cell faces.
        let exposed = grid.points().filter(|&p| grid.get(p) != 0).map(|p| FACES.iter().filter(|f| grid.get(add(p, f.0)) == 0).count()).sum::<usize>();
        assert!(s.faces.len() * 10 < exposed, "{} faces for {exposed} cell faces", s.faces.len());
    }

    #[test]
    fn the_3mf_package_holds_every_triangle_textured() {
        let world = World::open_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../worlds/My World")).unwrap();
        let mut materials = Materials::default();
        let mut grid = fill(&world, [59, 69, 94], [61, 71, 96], 4, &mut materials);
        seal(&mut grid);
        keep_largest(&mut grid);
        let s = surface(&grid, &materials, &Figures::default(), None);
        let atlas = print_atlas(&s.paints, &[], 2, 1.0);
        let png = png(&atlas.rgba, atlas.w, atlas.h).unwrap();
        let bytes = threemf(&s, 0.5, &atlas, 2, &png).unwrap();
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        for part in ["[Content_Types].xml", "_rels/.rels", "3D/_rels/3dmodel.model.rels", "3D/Textures/atlas.png"] {
            assert!(zip.by_name(part).is_ok(), "{part}");
        }
        let mut model = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("3D/3dmodel.model").unwrap(), &mut model).unwrap();
        assert!(model.contains("unit=\"millimeter\"") && model.contains("filter=\"nearest\""));
        let triangles: usize = s.faces.iter().map(|f| f.len() - 2).sum();
        assert_eq!(model.matches("<triangle ").count(), triangles);
        assert_eq!(model.matches("pid=\"2\" p1=").count(), triangles, "every triangle textured");
        assert_eq!(model.matches("<m:tex2coord ").count(), s.uvs.len());
    }

    /// Six times the signed volume enclosed by the faces, in half cells cubed.
    fn signed_volume6(s: &Surface) -> i64 {
        let tri = |a: [i64; 3], b: [i64; 3], c: [i64; 3]| a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
        s.faces
            .iter()
            .map(|f| {
                let p: Vec<[i64; 3]> = f.iter().map(|&(v, _)| s.vertices[v as usize].map(i64::from)).collect();
                (1..p.len() - 1).map(|k| tri(p[0], p[k], p[k + 1])).sum::<i64>()
            })
            .sum()
    }

    /// A merged face shows the same texel at every cell as the cell faces it
    /// replaced: the texture coordinate at each cell's centre, by the face's
    /// own mapping, falls inside the texel that cell showed before merging.
    #[test]
    fn merged_faces_keep_every_cell_on_its_texel() {
        let world = World::open_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../worlds/My World")).unwrap();
        let mut materials = Materials::default();
        let mut grid = fill(&world, [59, 69, 94], [62, 74, 97], 4, &mut materials);
        seal(&mut grid);
        fill_pockets(&mut grid);
        seal(&mut grid);
        keep_largest(&mut grid);
        let s = surface(&grid, &materials, &Figures::default(), None);
        // Each top face (+y, a constant y), as a polygon in (x, z) half cells
        // with its texture coordinates; sample the cells it covers.
        let mut checked = 0;
        for f in s.faces.iter().filter(|f| f.len() == 4) {
            let v: Vec<[i32; 3]> = f.iter().map(|&(vi, _)| s.vertices[vi as usize]).collect();
            if !v.iter().all(|p| p[1] == v[0][1]) || v.iter().map(|p| p[0]).min() == v.iter().map(|p| p[0]).max() {
                continue;
            }
            let (x0, x1) = (v.iter().map(|p| p[0]).min().unwrap() / 2, v.iter().map(|p| p[0]).max().unwrap() / 2);
            let (z0, z1) = (v.iter().map(|p| p[2]).min().unwrap() / 2, v.iter().map(|p| p[2]).max().unwrap() / 2);
            let y = v[0][1] / 2 - 1;
            if grid.get([x0, y, z0]) == 0 {
                continue; // a bottom face
            }
            // Bilinear in a rectangle is affine: interpolate from the corners.
            let uv = |k: usize| s.uvs[f[k].1 as usize];
            let corner = |x: i32, z: i32| (0..4).find(|&k| v[k][0] == 2 * x && v[k][2] == 2 * z).unwrap();
            let (c00, c10, c01) = (uv(corner(x0, z0)), uv(corner(x1, z0)), uv(corner(x0, z1)));
            for z in z0..z1 {
                for x in x0..x1 {
                    let (tx, tz) = (((x - x0) as f64 + 0.5) / (x1 - x0) as f64, ((z - z0) as f64 + 0.5) / (z1 - z0) as f64);
                    let u = c00.1 + (c10.1 - c00.1) * tx + (c01.1 - c00.1) * tz;
                    let w = c00.2 + (c10.2 - c00.2) * tx + (c01.2 - c00.2) * tz;
                    let local = [x, y, z].map(|a| (a - 1).rem_euclid(N) as u8);
                    // The cell's own texel on the top face: face_uv of its
                    // min corner, moved half a texel to the centre.
                    let (tu, tv) = face_uv(2, [local[0], local[1] + 1, local[2]]);
                    assert!((u - (tu as f64 + 0.5)).abs() < 0.1 && (w - (tv as f64 + 0.5)).abs() < 0.1, "cell {x},{z}: uv {u},{w} vs texel {tu},{tv}");
                    checked += 1;
                }
            }
        }
        assert!(checked > 100, "checked {checked} cells");
    }
}
