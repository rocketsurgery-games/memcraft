"""Opens print-export zips in Blender, assembled where they belong.

    blender --python scripts/print_open.py -- out/treehouse-lower.zip out/treehouse-upper.zip
    blender -b --python scripts/print_open.py -- out/treehouse-*.zip --blend out/treehouse.blend

Each zip becomes one object named after it, with its texture packed and set
to Closest, placed by the `# offset_mm` line the exporter writes so the pieces
of a split sit on each other (and the peg in its socket). `--explode MM` lifts
each piece above the one before by that much, to see the joint. With
`--blend`, saves the scene there.
"""

import os
import sys
import tempfile
import zipfile

import bpy
from mathutils import Vector


def args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    opts = {"blend": None, "explode": 0.0}
    for key, conv in (("--blend", os.path.abspath), ("--explode", float)):
        if key in argv:
            i = argv.index(key)
            opts[key[2:]] = conv(argv[i + 1])
            del argv[i:i + 2]
    if not argv:
        sys.exit("usage: blender --python scripts/print_open.py -- PIECE.zip... [--explode MM] [--blend OUT.blend]")
    return [os.path.abspath(a) for a in argv], opts


def offset(obj_path):
    """The piece's corner in the export box, in mm (OBJ axes: y up)."""
    with open(obj_path) as f:
        for line in f:
            if line.startswith("# offset_mm "):
                return [float(v) for v in line.split()[2:5]]
            if not line.startswith("#"):
                break
    return [0.0, 0.0, 0.0]


def open_piece(path, tmp):
    name = os.path.splitext(os.path.basename(path))[0]
    into = os.path.join(tmp, name)
    with zipfile.ZipFile(path) as z:
        z.extractall(into)
    before = set(bpy.data.objects)
    bpy.ops.wm.obj_import(filepath=os.path.join(into, "model.obj"), forward_axis="NEGATIVE_Z", up_axis="Y")
    (obj,) = [o for o in bpy.data.objects if o not in before]
    obj.name = obj.data.name = name
    for slot in obj.material_slots:
        if not slot.material:
            continue
        slot.material.name = f"{name} atlas"
        for node in slot.material.node_tree.nodes:
            if node.type == "TEX_IMAGE" and node.image:
                node.interpolation = "Closest"
                node.image.name = f"{name}.png"
                node.image.pack()  # the temp dir goes away
    # OBJ (x, y up, z) is Blender (x, -z... ) after the import's axis change:
    # x stays, OBJ y becomes Blender z, OBJ z becomes Blender -y.
    x, y, z = offset(os.path.join(into, "model.obj"))
    obj.location = Vector((x, -z, y))
    return obj


def frame_all(objs):
    """Points every 3D view at the pieces, in Material Preview."""
    if bpy.app.background:
        return
    for o in bpy.context.view_layer.objects:
        o.select_set(o in objs)
    bpy.context.view_layer.objects.active = objs[0]
    for window in bpy.context.window_manager.windows:
        for area in window.screen.areas:
            if area.type != "VIEW_3D":
                continue
            space = area.spaces.active
            space.shading.type = "MATERIAL"
            space.clip_end = 10000
            region = next(r for r in area.regions if r.type == "WINDOW")
            with bpy.context.temp_override(window=window, area=area, region=region):
                bpy.ops.view3d.view_selected()


def main():
    paths, opts = args()
    # Clear the startup scene in place (reloading the home file here would
    # leave the GUI's operators without a context).
    for o in list(bpy.data.objects):
        bpy.data.objects.remove(o)
    bpy.context.scene.unit_settings.system = "METRIC"
    bpy.context.scene.unit_settings.scale_length = 0.001
    bpy.context.scene.unit_settings.length_unit = "MILLIMETERS"
    with tempfile.TemporaryDirectory() as tmp:
        objs = [open_piece(p, tmp) for p in paths]
    for i, o in enumerate(objs):
        o.location.z += i * opts["explode"]
    for o in objs:
        d = o.dimensions
        print(f"{o.name}: {d.x:.1f} x {d.y:.1f} x {d.z:.1f} mm at {tuple(round(v, 1) for v in o.location)}")
    if opts["blend"]:
        bpy.ops.wm.save_as_mainfile(filepath=opts["blend"])
        print(f"saved: {opts['blend']}")
    # After the file has loaded and the window exists.
    bpy.app.timers.register(lambda: frame_all(objs), first_interval=0.5)


main()
