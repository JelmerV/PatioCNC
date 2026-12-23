#!/usr/bin/env python3
"""Pictures of the iris box for its gallery page (Blender's Cycles, on the CPU). Every part is built from the outlines and depths of
its sheet (website/gallery/iris-box/box.mjs) and put in its place, so a wrong cut shows. They are renders: say so where they are shown.
  pip install bpy numpy shapely    # Blender as a module; the wheel must match your Python
  scripts/iris-render.py out.jpg [--view trio|close|exploded] [--samples 96] [--width 1600]
"""
import argparse, json, math, os, subprocess
import bpy
from mathutils import Matrix, Vector
from mathutils.geometry import tessellate_polygon
from shapely.geometry import MultiPolygon, Polygon
from shapely.ops import unary_union

ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
ap.add_argument("out")
ap.add_argument("--view", default="trio", choices=["trio", "close", "exploded"])
ap.add_argument("--samples", type=int, default=96)
ap.add_argument("--width", type=int, default=1600)
a = ap.parse_args()

module = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "website", "gallery", "iris-box", "box.mjs")
code = "import(process.argv[1]).then(m => { const b = m.box(); b.turns = [0, .5, 1].map(t => b.angle(b.travel * t)); console.log(JSON.stringify(b)); })"
B = json.loads(subprocess.run(["node", "-e", code, module], check=True, capture_output=True, text=True).stdout)
Z, O, n = B["z"], B["options"], B["n"]
sheets = {p["id"]: p for p in B["parts"]}

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
link = scene.collection.objects.link


def wood(name, dark, light, scale, rough=0.5):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    N, L = m.node_tree.nodes, m.node_tree.links
    b = N["Principled BSDF"]
    b.inputs["Roughness"].default_value, b.inputs["Specular IOR Level"].default_value = rough, 0.25
    co, info, add, mp = N.new("ShaderNodeTexCoord"), N.new("ShaderNodeObjectInfo"), N.new("ShaderNodeVectorMath"), N.new("ShaderNodeMapping")
    mp.inputs["Scale"].default_value = (0.012 * scale, 0.16 * scale, 0.16 * scale)
    noise, ramp = N.new("ShaderNodeTexNoise"), N.new("ShaderNodeValToRGB")
    noise.inputs["Scale"].default_value, noise.inputs["Detail"].default_value, noise.inputs["Distortion"].default_value = 1.0, 9, 0.7
    for e, p, c in zip(ramp.color_ramp.elements, (0.3, 0.72), (dark, light)):
        e.position, e.color = p, (*c, 1)
    # every part comes from another spot in the plank
    far = N.new("ShaderNodeVectorMath")
    far.operation, far.inputs[1].default_value = "SCALE", (0, 0, 0)
    far.inputs["Scale"].default_value = 4000
    L.new(info.outputs["Random"], far.inputs[0])
    L.new(co.outputs["Object"], add.inputs[0]); L.new(far.outputs[0], add.inputs[1]); L.new(add.outputs[0], mp.inputs["Vector"])
    L.new(mp.outputs["Vector"], noise.inputs["Vector"]); L.new(noise.outputs["Fac"], ramp.inputs["Fac"]); L.new(ramp.outputs["Color"], b.inputs["Base Color"])
    soft = N.new("ShaderNodeBevel")  # edges broken with sandpaper
    soft.samples, soft.inputs["Radius"].default_value = 6, 0.45
    L.new(soft.outputs[0], b.inputs["Normal"])
    return m


WOOD = {"dark": wood("walnut", (0.045, 0.018, 0.009), (0.13, 0.057, 0.027), 1), "light": wood("maple", (0.5, 0.31, 0.14), (0.72, 0.5, 0.27), 1.4)}
brass = bpy.data.materials.new("brass")
brass.use_nodes = True
b = brass.node_tree.nodes["Principled BSDF"]
b.inputs["Base Color"].default_value, b.inputs["Roughness"].default_value, b.inputs["Metallic"].default_value = (0.9, 0.52, 0.13, 1), 0.3, 1.0


def solid(name, layers, material):
    """`layers`: (z low, z high, region) from the bottom up; walls for every layer, floors and tops only where they can be seen."""
    verts, faces = [], []
    polys = lambda g: [p for p in (g.geoms if isinstance(g, MultiPolygon) or g.geom_type == "GeometryCollection" else [g]) if p.geom_type == "Polygon" and p.area > 1e-4]

    def cap(g, z, up):
        for p in polys(g):
            rings = [[Vector((x, y, 0)) for x, y in r.coords[:-1]] for r in [p.exterior, *p.interiors]]
            flat, base = [v for r in rings for v in r], len(verts)
            verts.extend((v.x, v.y, z) for v in flat)
            for t in tessellate_polygon(rings):
                q = [flat[i] for i in t]
                ccw = (q[1] - q[0]).cross(q[2] - q[0]).z > 0
                faces.append([base + i for i in (t if ccw == up else t[::-1])])

    empty = Polygon()
    for k, (lo, hi, g) in enumerate(layers):
        cap(g.difference(layers[k + 1][2] if k + 1 < len(layers) else empty), hi, True)
        cap(g.difference(layers[k - 1][2] if k else empty), lo, False)
        for p in polys(g):
            for r in [p.exterior, *p.interiors]:
                c = list(r.coords[:-1]) if r.is_ccw else list(r.coords[:-1])[::-1]
                hole, m, base = r is not p.exterior, len(c), len(verts)
                verts.extend([(x, y, lo) for x, y in c] + [(x, y, hi) for x, y in c])
                for i in range(m):
                    f = [base + i, base + (i + 1) % m, base + m + (i + 1) % m, base + m + i]
                    faces.append(f[::-1] if hole else f)
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(verts, [], faces)
    mesh.materials.append(material)
    return mesh


def cut_part(part, keep, move=lambda x, y: (x, y)):
    """The solid that the cuts of a sheet leave of one part; `keep` picks the outline that is its outside."""
    shape = lambda l: Polygon([move(*p) for p in l]).buffer(0)
    outline = next(shape(l) for c in part["cuts"] if c["type"] == "outside" for l in c["loops"] if keep(shape(l)))
    gone = []
    for c in part["cuts"]:
        if c["type"] == "outside":
            continue
        if c.get("points"):
            area = unary_union([Polygon([(x + 1.5 * math.cos(k / 3), y + 1.5 * math.sin(k / 3)) for k in range(19)]) for x, y in (move(*p) for p in c["loops"])])
        else:
            area = Polygon()
            for l in c["loops"]:
                area = area.symmetric_difference(shape(l))  # as a pocket reads its outlines
        gone.append((c["depth"], area))
    t, levels = part["t"], sorted({0, part["t"], *(d for d, _ in gone if d < part["t"])})
    layers = [(t - hi, t - lo, outline.difference(unary_union([g for d, g in gone if d > lo + 1e-6]))) for lo, hi in zip(levels, levels[1:])]
    return solid(part["name"], layers[::-1], WOOD[part["wood"]])


meshes = {}
for key in ("base", "wall", "track", "ring", "cover"):
    p = sheets[key]
    meshes[key] = cut_part(p, lambda g: True, lambda x, y, w=p["w"] / 2: (x - w, y - w))
S = sheets["blades"]
near = lambda x, y: (lambda g: g.contains(Polygon([(x - .1, y - .1), (x + .1, y - .1), (x, y + .1)])))
sx, sy = S["spots"][0]
# as it lies on the sheet, face down; its frame is turned over below
meshes["blade"] = cut_part(S, near(20, 0), lambda x, y: (x - sx, y - sy))
bx, by = S["bars"][0]
rmin = near(B["reach"], 0)
meshes["runner"] = cut_part(S, rmin, lambda x, y: (x - bx, y - by))


def put(key, matrix):
    o = bpy.data.objects.new(key, meshes[key])
    o.matrix_world = matrix
    link(o)


def rod(x, y, z, length, r, place, top=0):
    bpy.ops.mesh.primitive_cylinder_add(vertices=48, radius=r, depth=length)
    o = bpy.context.object
    o.matrix_world = place @ Matrix.Translation((x, y, z + length / 2))
    o.data.materials.append(brass)
    if top:
        bpy.ops.mesh.primitive_uv_sphere_add(segments=32, ring_count=16, radius=1)
        s = bpy.context.object
        s.matrix_world = place @ Matrix.Translation((x, y, z + length)) @ Matrix.Diagonal((2.5, 2.5, 1.3, 1))
        s.data.materials.append(brass)
        for f in s.data.polygons:
            f.use_smooth = True


T, thin = O["thick"], O["thin"]
over = Matrix(((0, 1, 0, 0), (1, 0, 0, 0), (0, 0, -1, 0), (0, 0, 0, 1)))  # sheet to blade: x and y change places, face down becomes face up


def assemble(place, t, gap=0):
    """The box with its lid open from 0 to 1; `gap` pulls the layers apart."""
    s = B["travel"] * t
    turn = {0: 0, 0.5: 1, 1: 2}[t]
    lift = lambda k: Matrix.Translation((0, 0, k * gap))
    put("base", place)
    for i in range(O["walls"]):
        put("wall", place @ lift(0.9 * (i + 1)) @ Matrix.Translation((0, 0, thin + T * i)) @ Matrix.Rotation(0.7 * i, 4, "Z"))
    level = 0.9 * O["walls"]
    z = thin + T * O["walls"]
    put("track", place @ lift(level + 1) @ Matrix.Translation((0, 0, z)))
    deck = z + T - Z["recess"]  # what the blades lie on
    for i in range(n):
        q = place @ Matrix.Rotation(2 * math.pi * i / n, 4, "Z") @ Matrix.Translation((s, 0, 0))
        put("blade", q @ lift(level + 2.2) @ Matrix.Translation((0, 0, deck + thin)) @ over)
        put("runner", q @ lift(level + 1.75) @ Matrix.Translation((B["x0"], B["y0"], deck - Z["hang"])))
        rod(B["x0"], B["y0"], deck - Z["hang"], B["pinL"], O["pin"] / 2, q @ lift(level + 2.45))
    put("ring", place @ lift(level + 3.5) @ Matrix.Translation((0, 0, deck + thin)) @ Matrix.Rotation(-B["turns"][turn], 4, "Z"))
    put("cover", place @ lift(level + 4.1) @ Matrix.Translation((0, 0, z + T)))
    for x, y in B["screws"]:
        rod(x, y, z + T + thin - 8, 8.2, 1.2, place @ lift(level + 4.1 + (0.35 if gap else 0)), top=1)


R, H = B["outer"], B["height"]
at = lambda x, y, a=0.0: Matrix.Translation((x, y, 0)) @ Matrix.Rotation(a, 4, "Z")
if a.view == "trio":
    assemble(at(0, 0, 0.1), 0.5)
    assemble(at(-1.95 * R, 1.35 * R, 0.5), 0)
    assemble(at(1.95 * R, 1.35 * R, 0.25), 1)
    aim, eye, lens, ratio = Vector((0, 0.5 * R, 0.42 * H)), Vector((-0.1 * R, -6.4 * R, 7.2 * R)), 51, 0.56
elif a.view == "close":
    assemble(at(0, 0, 0.1), 0.5)
    aim, eye, lens, ratio = Vector((-0.02 * R, -0.04 * R, H - 8)), Vector((-0.7 * R, -2.3 * R, 3.1 * R)), 66, 0.62
else:
    assemble(at(0, 0, 0.1), 0.5, 42)
    tall = H + 42 * (0.9 * O["walls"] + 4.1)
    aim, eye, lens, ratio = Vector((0, 0, tall * 0.485)), Vector((-3.2 * R, -11 * R, tall * 0.5 + 6.6 * R)), 97, 1.3

table = bpy.data.materials.new("table")
table.use_nodes = True
table.node_tree.nodes["Principled BSDF"].inputs["Base Color"].default_value = (0.62, 0.6, 0.56, 1)
table.node_tree.nodes["Principled BSDF"].inputs["Roughness"].default_value = 0.6
bpy.ops.mesh.primitive_plane_add(size=9000, location=(0, 0, -0.05))
bpy.context.object.data.materials.append(table)


def light(x, y, h, size, power, colour):
    lamp = bpy.data.lights.new("lamp", "AREA")
    lamp.size, lamp.energy, lamp.color = size * R, power * R * R, colour
    o = bpy.data.objects.new("lamp", lamp)
    o.location = Vector((x, y, h)) * R + Vector((0, 0, aim.z))
    o.rotation_euler = (aim - o.location).to_track_quat("-Z", "Y").to_euler()
    link(o)


light(-4.6, 2.2, 4.6, 2.2, 900, (1, 0.93, 0.84))
light(4.5, -3.0, 5.0, 4.0, 260, (0.86, 0.92, 1))
light(0, 5.5, 5.0, 3.0, 260, (1, 0.96, 0.9))
world = bpy.data.worlds.new("world")
world.use_nodes = True
world.node_tree.nodes["Background"].inputs[0].default_value = (0.75, 0.78, 0.82, 1)
world.node_tree.nodes["Background"].inputs[1].default_value = 0.32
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
