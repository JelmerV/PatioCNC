#!/usr/bin/env python3
"""Pictures of the clamp rack for its gallery page (Blender's Cycles, on the CPU). The wood is built from the outlines on the cut sheets
(website/gallery/clamp-rack/rack.mjs) and put in its place, so a wrong cut shows; the clamps are the simplified ones of the drawings.
They are renders: say so where they are shown.
  pip install bpy numpy shapely    # Blender as a module; the wheel must match your Python
  scripts/clamp-rack-render.py out.jpg [--view pair|close|exploded] [--samples 96] [--width 1600]
"""
import argparse, json, math, os, subprocess
import bpy
from mathutils import Matrix, Vector
from mathutils.geometry import tessellate_polygon
from shapely.geometry import Polygon
from shapely.ops import unary_union

ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
ap.add_argument("out")
ap.add_argument("--view", default="pair", choices=["pair", "close", "exploded"])
ap.add_argument("--samples", type=int, default=96)
ap.add_argument("--width", type=int, default=1600)
a = ap.parse_args()

folder = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "website", "gallery", "clamp-rack")
code = """Promise.all(['rack.mjs', 'assembly.mjs'].map(f => import(process.argv[1] + '/' + f))).then(([r, s]) => {
  const b = r.rack(), W = b.o.width;
  const clamps = b.rows.flatMap(w => w.slots.map(c => s.clampBoxes(b, c).map(([x1, x2, d1, d2, z1, z2, m]) => ({
    m, x: w.side < 0 ? [x1, x2] : [W - x2, W - x1], y: [w.side * (w.front - d1), w.side * (w.front - d2)].sort((p, q) => p - q), z: [w.z + z1, w.z + z2] }))));
  const { t, high, floor, casterAt } = b;
  console.log(JSON.stringify({ t, W, high, floor, casterAt, clamps, frames: s.frames(b), across: b.sheets.flatMap(s => s.placed.filter(q => q.rot % 2).map(q => q.part.id)), parts: b.parts.map(({ row, ...p }) => p) }));
});"""
B = json.loads(subprocess.run(["node", "-e", code, folder], check=True, capture_output=True, text=True).stdout)
T, W, HIGH = B["t"], B["W"], B["high"]

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
link = scene.collection.objects.link


def plain(name, colour, rough, metal=0.0):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    s = m.node_tree.nodes["Principled BSDF"]
    s.inputs["Base Color"].default_value, s.inputs["Roughness"].default_value, s.inputs["Metallic"].default_value = (*colour, 1), rough, metal
    return m


def plywood(name, dark, light, across=False):
    """Birch plywood: quiet grain along X of the part on its faces (along Y when `across`), thin layers on its edges."""
    m = plain(name, light, 0.55)
    N, L = m.node_tree.nodes, m.node_tree.links
    s = N["Principled BSDF"]
    s.inputs["Specular IOR Level"].default_value = 0.25
    co, info, far, add, mp = (N.new(k) for k in ("ShaderNodeTexCoord", "ShaderNodeObjectInfo", "ShaderNodeVectorMath", "ShaderNodeVectorMath", "ShaderNodeMapping"))
    far.operation, far.inputs["Scale"].default_value = "SCALE", 4000  # every part comes from another spot of the sheet
    mp.inputs["Scale"].default_value = (0.035, 0.0022, 0.035) if across else (0.0022, 0.035, 0.035)
    noise, grain = N.new("ShaderNodeTexNoise"), N.new("ShaderNodeValToRGB")
    noise.inputs["Scale"].default_value, noise.inputs["Detail"].default_value, noise.inputs["Distortion"].default_value = 1.0, 8, 0.6
    for e, p, c in zip(grain.color_ramp.elements, (0.3, 0.7), (dark, light)):
        e.position, e.color = p, (*c, 1)
    L.new(info.outputs["Random"], far.inputs[0]); L.new(co.outputs["Object"], add.inputs[0]); L.new(far.outputs[0], add.inputs[1])
    L.new(add.outputs[0], mp.inputs["Vector"]); L.new(mp.outputs["Vector"], noise.inputs["Vector"]); L.new(noise.outputs["Fac"], grain.inputs["Fac"])
    xyz, layer, stripes, nxyz, flat, edge, mix = (N.new(k) for k in ("ShaderNodeSeparateXYZ", "ShaderNodeMath", "ShaderNodeValToRGB", "ShaderNodeSeparateXYZ", "ShaderNodeMath", "ShaderNodeMath", "ShaderNodeMix"))
    layer.operation, layer.inputs[1].default_value = "PINGPONG", T / 13
    L.new(co.outputs["Object"], xyz.inputs[0]); L.new(xyz.outputs[2], layer.inputs[0])
    scale = N.new("ShaderNodeMath")
    scale.operation, scale.inputs[1].default_value = "MULTIPLY", 13 / T
    L.new(layer.outputs[0], scale.inputs[0]); L.new(scale.outputs[0], stripes.inputs["Fac"])
    for e, p, c in zip(stripes.color_ramp.elements, (0.4, 0.6), ([v * 0.42 for v in dark], light)):
        e.position, e.color = p, (*c, 1)
    L.new(co.outputs["Normal"], nxyz.inputs[0]); L.new(nxyz.outputs[2], flat.inputs[0])
    flat.operation, edge.operation, edge.inputs[1].default_value = "ABSOLUTE", "LESS_THAN", 0.5
    L.new(flat.outputs[0], edge.inputs[0])
    mix.data_type = "RGBA"
    L.new(edge.outputs[0], mix.inputs["Factor"])
    L.new(grain.outputs["Color"], mix.inputs[6]); L.new(stripes.outputs["Color"], mix.inputs[7]); L.new(mix.outputs[2], s.inputs["Base Color"])
    soft = N.new("ShaderNodeBevel")  # edges broken with sandpaper
    soft.samples, soft.inputs["Radius"].default_value = 6, 1.0
    L.new(soft.outputs[0], s.inputs["Normal"])
    return m


PLY = [plywood("birch", (0.52, 0.34, 0.17), (0.74, 0.55, 0.33), k) for k in (False, True)]  # as the part lies on its sheet
WEDGE = plywood("wedge", (0.13, 0.055, 0.025), (0.22, 0.1, 0.045))
M = {
    "steel": plain("steel", (0.55, 0.57, 0.58), 0.32, 1), "iron": plain("iron", (0.055, 0.06, 0.065), 0.5, 0.4), "black": plain("black", (0.012, 0.013, 0.014), 0.42),
    "red": plain("red", (0.42, 0.022, 0.014), 0.4), "green": plain("green", (0.012, 0.12, 0.085), 0.42), "handle": plain("handle", (0.42, 0.2, 0.07), 0.4),
}


def flat_part(part):
    """The part as cut: its face at z = 0 and the wood below it."""
    shape = Polygon(part["outline"]).buffer(0).difference(unary_union([Polygon(l).buffer(0) for k in ("slots", "mortises", "windows") for l in part[k]] or [Polygon()]))
    assert shape.geom_type == "Polygon", part["name"] + " falls apart"
    verts, faces = [], []
    rings = [[Vector((x, y, 0)) for x, y in r.coords[:-1]] for r in [shape.exterior, *shape.interiors]]
    flat = [v for r in rings for v in r]
    for z in (0, -T):
        base = len(verts)
        verts.extend((v.x, v.y, z) for v in flat)
        for tri in tessellate_polygon(rings):
            q = [flat[i] for i in tri]
            ccw = (q[1] - q[0]).cross(q[2] - q[0]).z > 0
            faces.append([base + i for i in (tri if ccw == (z == 0) else tri[::-1])])
    for r in [shape.exterior, *shape.interiors]:
        c = list(r.coords[:-1])
        c, hole, m, base = c if r.is_ccw else c[::-1], r is not shape.exterior, len(c), len(verts)
        verts.extend([(x, y, -T) for x, y in c] + [(x, y, 0) for x, y in c])
        for i in range(m):
            f = [base + i, base + (i + 1) % m, base + m + (i + 1) % m, base + m + i]
            faces.append(f[::-1] if hole else f)
    mesh = bpy.data.meshes.new(part["name"])
    mesh.from_pydata(verts, [], faces)
    mesh.materials.append(WEDGE if part["id"].startswith("wedge") else PLY[part["id"] in B["across"]])
    return mesh


meshes = {p["id"]: flat_part(p) for p in B["parts"] if p["id"] in B["frames"]}


def put(mesh, matrix):
    o = bpy.data.objects.new(mesh.name, mesh)
    o.matrix_world = matrix
    link(o)
    return o


def rod(p, q, r, material):
    p, q = Vector(p), Vector(q)
    bpy.ops.mesh.primitive_cylinder_add(vertices=48, radius=r, depth=(q - p).length)
    o = bpy.context.object
    o.data.materials.append(material)
    for f in o.data.polygons:
        f.use_smooth = len(f.vertices) == 4
    return o, Matrix.Translation((p + q) / 2) @ (q - p).to_track_quat("Z", "Y").to_matrix().to_4x4()


def block(x, y, z, material, soft=2.0):
    size = [x[1] - x[0], y[1] - y[0], z[1] - z[0]]
    bpy.ops.mesh.primitive_cube_add(size=1)
    o = bpy.context.object
    o.data.transform(Matrix.Diagonal((*size, 1)))
    o.data.materials.append(material)
    v = o.modifiers.new("soft", "BEVEL")
    v.width, v.segments = min(soft, min(size) * 0.3), 3
    return o, Matrix.Translation([sum(k) / 2 for k in (x, y, z)])


def assemble(place, clamps=True, gap=0.0):
    """The rack; `gap` pulls the parts away from each other."""
    for key, mesh in meshes.items():
        f = B["frames"][key]
        u, v, w, o = Vector(f["u"]), Vector(f["v"]), -Vector(f["n"]) / T, Vector(f["o"])
        side = 1 if o.x > W / 2 else -1
        if key.startswith("end"):
            o.x += side * gap
        elif key.startswith("wedge"):
            o.x += side * gap * 1.45
        elif key.startswith("comb"):
            o.z += gap * 0.42
        put(mesh, place @ Matrix(((u.x, v.x, w.x, o.x), (u.y, v.y, w.y, o.y), (u.z, v.z, w.z, o.z), (0, 0, 0, 1))))
    if gap:
        return
    made = []
    if clamps:
        for c in B["clamps"]:
            for q in c:
                x, y, z = q["x"], q["y"], q["z"]
                mid = (sum(x) / 2, sum(y) / 2)
                if q["m"] == "handle":
                    made.append(rod((*mid, z[0]), (*mid, z[1]), (x[1] - x[0]) / 2, M["handle"]))
                elif q["m"] == "steel" and z[1] < 0.93 * HIGH and abs((x[1] - x[0]) - (y[1] - y[0])) < 0.1:
                    made.append(rod((*mid, z[0]), (*mid, z[1]), (x[1] - x[0]) / 2, M["steel"]))
                else:
                    made.append(block(x, y, z, M[q["m"]], 1.0 if q["m"] == "steel" else 4.0))
    if B["casterAt"]:
        r = (B["floor"] - 22) / 2
        for x in (B["casterAt"][0], W - B["casterAt"][0]):
            for y in (-B["casterAt"][1], B["casterAt"][1]):
                made += [rod((x, y - 12, r), (x, y + 12, r), r, M["black"]), rod((x, y - 13, r), (x, y + 13, r), r * 0.55, M["steel"])]
                made += [block((x - 22, x + 22), (y + s - 1.5, y + s + 1.5), (r - 8, B["floor"] - 4), M["steel"]) for s in (-16, 16)]
                made.append(block((x - 30, x + 30), (y - 30, y + 30), (B["floor"] - 5, B["floor"]), M["steel"]))
    for o, m in made:
        o.matrix_world = place @ m


centre = Matrix.Translation((-W / 2, 0, 0))
turn = lambda x, y, deg: Matrix.Translation((x, y, 0)) @ Matrix.Rotation(math.radians(deg), 4, "Z") @ centre
if a.view == "pair":
    assemble(turn(-640, 0, -28))
    assemble(turn(900, 560, -28), clamps=False)
    aim, eye, lens, ratio = Vector((110, 200, HIGH * 0.485)), Vector((-250, -6700, 2500)), 77, 0.675
elif a.view == "close":
    assemble(turn(0, 0, 0))
    aim, eye, lens, ratio = Vector((W / 2 - 190, -40, HIGH - 170)), Vector((W / 2 + 830, -1500, HIGH + 620)), 62, 0.6875
else:
    assemble(turn(0, 0, -28), gap=330)
    aim, eye, lens, ratio = Vector((0, 0, HIGH * 0.48)), Vector((-300, -7600, 2900)), 88, 0.6875
bpy.context.view_layer.update()

bpy.ops.mesh.primitive_plane_add(size=60000, location=(0, 0, 0 if a.view != "exploded" else -20))
bpy.context.object.data.materials.append(plain("floor", (0.6, 0.59, 0.56), 0.6))


def light(x, y, h, size, power, colour):
    lamp = bpy.data.lights.new("lamp", "AREA")
    lamp.size, lamp.energy, lamp.color = size, power * 1e6, colour
    o = bpy.data.objects.new("lamp", lamp)
    o.location = Vector((x, y, h))
    o.rotation_euler = (aim - o.location).to_track_quat("-Z", "Y").to_euler()
    link(o)


light(-3600, -2600, 4300, 1900, 290, (1, 0.94, 0.86))
light(4200, -3200, 3200, 3000, 85, (0.86, 0.92, 1))
light(600, 4200, 4200, 2600, 125, (1, 0.97, 0.92))
world = bpy.data.worlds.new("world")
world.use_nodes = True
world.node_tree.nodes["Background"].inputs[0].default_value = (0.78, 0.81, 0.85, 1)
world.node_tree.nodes["Background"].inputs[1].default_value = 0.55
scene.world = world
cam = bpy.data.cameras.new("cam")
cam.lens, cam.clip_end = lens, 1e5
view = bpy.data.objects.new("cam", cam)
view.location, view.rotation_euler = eye, (aim - eye).to_track_quat("-Z", "Y").to_euler()
link(view)
scene.camera = view
scene.render.engine = "CYCLES"
scene.cycles.device, scene.cycles.samples, scene.cycles.use_denoising = "CPU", a.samples, True
scene.view_settings.view_transform, scene.view_settings.look = "AgX", "AgX - Medium High Contrast"
scene.render.resolution_x, scene.render.resolution_y = a.width, round(a.width * ratio)
scene.render.image_settings.file_format, scene.render.image_settings.quality = "JPEG", 88
scene.render.filepath = os.path.abspath(a.out)
bpy.ops.render.render(write_still=True)
