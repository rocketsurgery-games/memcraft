"""Checks a print-export zip the way the print shop will see it, in Blender.

    blender -b --python scripts/print_check.py -- out/print.zip [--blend out/print.blend]

Imports model.obj from the zip, sets its texture to Closest (sharp pixels),
and reports: size in mm, whether the mesh is closed (no holes, no edges shared
by more than two faces), how many separate pieces it has, and whether the
texture loaded. Renders `<zip>.preview.png` next to the zip, plus
`<zip>.bottom.png` (the underside seen straight on, flat-lit, where the QR
code goes; `zbarimg` can read it), and optionally
saves a .blend for hand edits. Exits non-zero if the mesh is not printable.
"""

import math
import os
import sys
import tempfile
import zipfile

import bmesh
import bpy
from mathutils import Vector


def args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    if not argv:
        sys.exit("usage: blender -b --python scripts/print_check.py -- PRINT.zip [--blend OUT.blend]")
    blend = None
    if "--blend" in argv:
        i = argv.index("--blend")
        blend = os.path.abspath(argv[i + 1])
        del argv[i:i + 2]
    return os.path.abspath(argv[0]), blend


def import_zip(path, into):
    with zipfile.ZipFile(path) as z:
        names = set(z.namelist())
        missing = {"model.obj", "model.mtl", "atlas.png"} - names
        if missing:
            sys.exit(f"FAIL: zip lacks {sorted(missing)}")
        z.extractall(into)
    for o in list(bpy.data.objects):
        bpy.data.objects.remove(o)
    # The exporter writes y up and millimetres; keep the numbers as they are.
    bpy.ops.wm.obj_import(filepath=os.path.join(into, "model.obj"), forward_axis="NEGATIVE_Z", up_axis="Y")
    objs = [o for o in bpy.context.scene.objects if o.type == "MESH"]
    if len(objs) != 1:
        sys.exit(f"FAIL: expected one mesh object, got {len(objs)}")
    return objs[0]


def sharp_textures(obj):
    """Sets every image node to Closest; returns the images found."""
    images = []
    for slot in obj.material_slots:
        if not slot.material or not slot.material.use_nodes:
            continue
        for node in slot.material.node_tree.nodes:
            if node.type == "TEX_IMAGE" and node.image:
                node.interpolation = "Closest"
                node.image.pack()  # so a saved .blend carries it
                images.append(node.image)
    return images


def check_mesh(obj):
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    # The OBJ importer may keep duplicate vertices apart; the exporter shares
    # them, so merging by distance must change nothing that matters.
    before = len(bm.verts)
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-4)
    doubles = before - len(bm.verts)
    boundary = sum(1 for e in bm.edges if len(e.link_faces) < 2)
    over = sum(1 for e in bm.edges if len(e.link_faces) > 2)
    wire = sum(1 for e in bm.edges if not e.link_faces)
    bad_verts = sum(1 for v in bm.verts if not v.is_manifold)
    # Pieces: face islands through shared edges.
    seen, pieces = set(), 0
    for f in bm.faces:
        if f.index in seen:
            continue
        pieces += 1
        todo = [f]
        seen.add(f.index)
        while todo:
            g = todo.pop()
            for e in g.edges:
                for h in e.link_faces:
                    if h.index not in seen:
                        seen.add(h.index)
                        todo.append(h)
    bm.normal_update()
    volume = bm.calc_volume(signed=True)
    faces, verts = len(bm.faces), len(bm.verts)
    bm.free()
    return dict(doubles=doubles, boundary=boundary, over=over, wire=wire, bad_verts=bad_verts,
                pieces=pieces, volume=volume, faces=faces, verts=verts)


def preview(obj, out):
    scene = bpy.context.scene
    corners = [obj.matrix_world @ Vector(c) for c in obj.bound_box]
    lo = Vector([min(c[i] for c in corners) for i in range(3)])
    hi = Vector([max(c[i] for c in corners) for i in range(3)])
    centre, size = (lo + hi) / 2, (hi - lo).length
    cam_data = bpy.data.cameras.new("preview")
    cam_data.type = "ORTHO"
    cam_data.ortho_scale = size * 1.05
    cam = bpy.data.objects.new("preview", cam_data)
    scene.collection.objects.link(cam)
    d = Vector((1.0, -1.2, 0.9)).normalized()
    cam.location = centre + d * size * 2
    cam.rotation_euler = (-d).to_track_quat("-Z", "Y").to_euler()
    cam_data.clip_end = size * 10
    scene.camera = cam
    sun = bpy.data.objects.new("sun", bpy.data.lights.new("sun", "SUN"))
    sun.data.energy = 3.0
    sun.rotation_euler = (math.radians(40), 0, math.radians(30))
    scene.collection.objects.link(sun)
    world = scene.world or bpy.data.worlds.new("World")
    scene.world = world
    world.use_nodes = True
    bg = world.node_tree.nodes.get("Background")
    if bg:
        bg.inputs[0].default_value = (0.8, 0.8, 0.8, 1)
        bg.inputs[1].default_value = 0.8
    scene.render.engine = "BLENDER_EEVEE" if "BLENDER_EEVEE" in {e.identifier for e in bpy.types.RenderSettings.bl_rna.properties["engine"].enum_items} else "BLENDER_WORKBENCH"
    scene.render.resolution_x, scene.render.resolution_y = 1000, 1000
    scene.render.filepath = out
    try:
        bpy.ops.render.render(write_still=True)
    except RuntimeError as e:  # EEVEE needs a GPU context; fall back
        print(f"note: {scene.render.engine} failed ({e}); using Workbench")
        scene.render.engine = "BLENDER_WORKBENCH"
        scene.display.shading.color_type = "TEXTURE"
        bpy.ops.render.render(write_still=True)


def bottom(obj, out):
    """The underside, orthographic and flat-lit (texture colours only), with
    the model's +x to the right, as a phone held under it sees it."""
    scene = bpy.context.scene
    corners = [obj.matrix_world @ Vector(c) for c in obj.bound_box]
    lo = Vector([min(c[i] for c in corners) for i in range(3)])
    hi = Vector([max(c[i] for c in corners) for i in range(3)])
    cam_data = bpy.data.cameras.new("bottom")
    cam_data.type = "ORTHO"
    cam_data.ortho_scale = max(hi.x - lo.x, hi.y - lo.y) * 1.1
    cam_data.clip_end = (hi.z - lo.z) * 4
    cam = bpy.data.objects.new("bottom", cam_data)
    scene.collection.objects.link(cam)
    cam.location = Vector(((lo.x + hi.x) / 2, (lo.y + hi.y) / 2, lo.z - (hi.z - lo.z)))
    cam.rotation_euler = Vector((0, 0, 1)).to_track_quat("-Z", "Y").to_euler()
    scene.camera = cam
    scene.render.engine = "BLENDER_WORKBENCH"
    scene.display.shading.light = "FLAT"
    scene.display.shading.color_type = "TEXTURE"
    scene.render.resolution_x, scene.render.resolution_y = 1000, 1000
    scene.render.filepath = out
    bpy.ops.render.render(write_still=True)


def main():
    path, blend = args()
    with tempfile.TemporaryDirectory() as tmp:
        obj = import_zip(path, tmp)
        images = sharp_textures(obj)
        m = check_mesh(obj)
        dims = obj.dimensions
        print(f"\n== {os.path.basename(path)}")
        print(f"size: {dims.x:.1f} x {dims.y:.1f} x {dims.z:.1f} mm (Blender x, y, z; z up)")
        print(f"mesh: {m['faces']} faces, {m['verts']} vertices, volume {m['volume'] / 1000:.1f} cm3")
        for im in images:
            print(f"texture: {im.name} {im.size[0]}x{im.size[1]} px, interpolation set to Closest")
        problems = []
        if not images or any(im.size[0] == 0 for im in images):
            problems.append("texture missing or unreadable")
        if m["doubles"]:
            problems.append(f"{m['doubles']} duplicate vertices (merged for the check)")
        if m["boundary"]:
            problems.append(f"{m['boundary']} open edges (holes)")
        if m["over"]:
            problems.append(f"{m['over']} edges shared by more than two faces")
        if m["wire"]:
            problems.append(f"{m['wire']} loose edges")
        if m["bad_verts"]:
            problems.append(f"{m['bad_verts']} non-manifold vertices")
        if m["pieces"] != 1:
            problems.append(f"{m['pieces']} separate pieces")
        if m["volume"] <= 0:
            problems.append("normals point inwards (negative volume)")
        print("manifold: " + ("yes, one closed piece" if not problems else "NO"))
        for p in problems:
            print(f"  problem: {p}")
        out = os.path.splitext(path)[0] + ".preview.png"
        preview(obj, out)
        print(f"preview: {out}")
        if blend:
            bpy.ops.wm.save_as_mainfile(filepath=blend)
            print(f"saved: {blend}")
        out = os.path.splitext(path)[0] + ".bottom.png"
        bottom(obj, out)
        print(f"bottom: {out}")
    sys.exit(1 if problems else 0)


main()
