#!/usr/bin/env python3
"""Pictures of the robin feeder (Blender's Cycles, on the CPU). Every wooden part is the simulated cut of its project in
website/gallery/robin-feeder/example: the top of the stock after the G-code was replayed, trimmed to the outline and put in its place. The
wood grain, the seed, the paint in the eyes and the cord are for the picture. They are renders: say so where they are shown.
  cargo build --example heightmap
  pip install bpy numpy shapely    # Blender as a module; the wheel must match your Python
  scripts/robin-feeder-render.py out.jpg [--view front|back|open|parts] [--samples 96] [--width 1600]
"""
import argparse, json, math, os, random, subprocess, tempfile, warnings
import bpy
import numpy as np
import shapely
import shapely.affinity
from mathutils import Matrix, Vector
from shapely.geometry import Point, Polygon

warnings.filterwarnings("ignore", category=DeprecationWarning)
ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
ap.add_argument("out")
ap.add_argument("--view", default="front", choices=["front", "back", "open", "parts"])
ap.add_argument("--samples", type=int, default=96)
ap.add_argument("--width", type=int, default=1600)
ap.add_argument("--projects")
a = ap.parse_args()
root = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
folder = a.projects or os.path.join(root, "website", "gallery", "robin-feeder", "example")
random.seed(4)

# the feeder, as in examples/robin_feeder/design.rs
T, LONG, TONGUE, APEX, EAVE, TRAY_TOP, PANE = 12.0, 220.0, 3.6, 205.0, -13.4, 44.0, 3.0
BEAK, CORD, FOOT, LEAN = 190.0, 258.0, (31.0, 58.0), 0.22
R2 = math.sqrt(2)

# ---- the projects ----


def read(name):
    with open(os.path.join(folder, name + ".patio"), encoding="utf-8") as f:
        return json.load(f)


def outline(project, name):
    """The outline called `name` in mm; curves are flattened."""
    s = next(l for l in project["data"]["loops"] if l.get("name") == name)
    if s.get("pts"):
        p = s["pts"]
        return Polygon([(x / 1000, y / 1000) for x, y in zip(p[::2], p[1::2])])
    pts, at = [], s["cv"]["s"]
    if s["cv"]["g"][0][0] == "A":  # a circle: two half arcs
        (x, y), (u, v) = at, s["cv"]["g"][0][1:3]
        return Point((x + u) / 2, (y + v) / 2).buffer(math.hypot(u - x, v - y) / 2, 32)
    for g in s["cv"]["g"]:
        c1, c2, to = g[1:3], g[3:5], g[5:7]
        for k in range(40):
            t, u = k / 40, 1 - k / 40
            pts.append(tuple(u**3 * at[i] + 3 * u * u * t * c1[i] + 3 * u * t * t * c2[i] + t**3 * to[i] for i in (0, 1)))
        at = to
    return Polygon(pts)


def surface(project, keep=lambda o: True):
    """The simulated top of the board as a function: 0 at the top, negative where it is cut. `keep` leaves operations out."""
    d = json.loads(json.dumps(project))
    D = d["data"]
    D["ops"] = [o for o in D["ops"] if keep(o)]
    ids = {o["id"] for o in D["ops"]}
    linked = {g["id"] for g in D.get("groups", []) if g.get("linked")}
    if len(ids) < len(project["data"]["ops"]):
        D["groups"] = [g for g in D["groups"] if g["id"] not in linked]
        D["loops"] = [l for l in D["loops"] if l.get("grp") not in linked]
        D["act"] = min(ids)
        for l in D["loops"]:
            used = l.get("op", 0)
            used = [i for i in (used if isinstance(used, list) else [used]) if i in ids]
            l["op"] = used[0] if len(used) == 1 else used or 0
    with tempfile.TemporaryDirectory() as tmp:
        src, hm = os.path.join(tmp, "a.patio"), os.path.join(tmp, "a.hm")
        with open(src, "w", encoding="utf-8") as f:
            json.dump(d, f)
        subprocess.run([os.path.join(root, "target", "debug", "examples", "heightmap"), src, hm, "4"], check=True, stdout=subprocess.DEVNULL)
        with open(hm, "rb") as f:
            h = json.loads(f.readline())
            z = np.frombuffer(f.read(), "<f4").reshape(h["ny"], h["nx"])

    def at(x, y):
        i = np.clip(((x - h["ox"]) / h["cell"]).astype(int), 0, h["nx"] - 1)
        j = np.clip(((y - h["oy"]) / h["cell"]).astype(int), 0, h["ny"] - 1)
        return z[j, i]

    return at


# ---- meshes ----
bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
link = scene.collection.objects.link


def board(name, shape, top, bottom, place, materials, paint=None, step=0.3):
    """A part from the heights of its two faces (mm, 0 the uncut top and −T the underside) inside `shape`.
    `place` puts points of the sheet into the feeder; `paint` picks a material for points of the top."""
    x0, y0, x1, y1 = shape.bounds
    X, Y = np.meshgrid(np.arange(x0 - step, x1 + 2 * step, step), np.arange(y0 - step, y1 + 2 * step, step))
    inside = shapely.contains_xy(shape, X, Y)
    # the points along the rim move onto the outline and take the height a little inside it
    pad = np.pad(inside, 1)
    full = pad[1:-1, 1:-1] & pad[:-2, 1:-1] & pad[2:, 1:-1] & pad[1:-1, :-2] & pad[1:-1, 2:] & pad[:-2, :-2] & pad[2:, 2:] & pad[:-2, 2:] & pad[2:, :-2]
    rim = inside & ~full
    px, py, sx, sy = X.copy(), Y.copy(), X.copy(), Y.copy()
    edge = shape.exterior
    pts = shapely.points(X[rim], Y[rim])
    on = shapely.line_interpolate_point(edge, shapely.line_locate_point(edge, pts))
    ox, oy = shapely.get_x(on), shapely.get_y(on)
    inner = shape.buffer(-0.45).exterior if shape.buffer(-0.45).geom_type == "Polygon" else edge
    into = shapely.line_interpolate_point(inner, shapely.line_locate_point(inner, pts))
    px[rim], py[rim], sx[rim], sy[rim] = ox, oy, shapely.get_x(into), shapely.get_y(into)
    hi, lo = top(sx, sy), np.maximum(bottom(sx, sy), -T)
    solid = inside & (hi - lo > 0.05)
    cell = solid[:-1, :-1] & solid[1:, :-1] & solid[:-1, 1:] & solid[1:, 1:]
    index = np.full(solid.shape, -1)
    used = np.zeros_like(solid)
    used[:-1, :-1] |= cell; used[1:, :-1] |= cell; used[:-1, 1:] |= cell; used[1:, 1:] |= cell
    n = int(used.sum())
    index[used] = np.arange(n)
    P = lambda z: np.stack(place(px[used], py[used], z[used]), axis=1)
    verts = np.concatenate([P(hi), P(lo)])
    A, B, C, D = index[:-1, :-1][cell], index[:-1, 1:][cell], index[1:, 1:][cell], index[1:, :-1][cell]
    faces = [np.stack([A, B, C, D], 1), np.stack([D, C, B, A], 1) + n]
    pc = np.pad(cell, 1)
    for (di, dj), (p, q) in {(-1, 0): ((0, 0), (0, 1)), (1, 0): ((1, 1), (1, 0)), (0, -1): ((1, 0), (0, 0)), (0, 1): ((0, 1), (1, 1))}.items():
        side = cell & ~pc[1 + di : pc.shape[0] - 1 + di, 1 + dj : pc.shape[1] - 1 + dj]
        j, i = np.nonzero(side)
        u, v = index[j + p[0], i + p[1]], index[j + q[0], i + q[1]]
        faces.append(np.stack([u, u + n, v + n, v], 1))
    F = np.concatenate(faces)
    me = bpy.data.meshes.new(name)
    me.from_pydata(verts, [], F.tolist())
    for m in materials:
        me.materials.append(m)
    if paint is not None:
        mid = paint(0.25 * (px[:-1, :-1] + px[1:, :-1] + px[:-1, 1:] + px[1:, 1:])[cell], 0.25 * (py[:-1, :-1] + py[1:, :-1] + py[:-1, 1:] + py[1:, 1:])[cell], 0.5 * (hi[:-1, :-1] + hi[1:, 1:])[cell])
        idx = np.zeros(len(F), dtype=np.int32)
        idx[: len(mid)] = mid
        me.polygons.foreach_set("material_index", idx)
    me.update()
    o = bpy.data.objects.new(name, me)
    link(o)
    return o


def material(name, color, rough=0.5, **more):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    b = m.node_tree.nodes["Principled BSDF"]
    b.inputs["Base Color"].default_value, b.inputs["Roughness"].default_value = (*color, 1), rough
    for k, v in more.items():
        b.inputs[k.replace("_", " ")].default_value = v
    return m


def wood(name, dark, light, along, far, rough=0.6):
    """Wood with its grain along one axis of the feeder (`along` a unit vector)."""
    m = material(name, light, rough)
    N, L = m.node_tree.nodes, m.node_tree.links
    co = N.new("ShaderNodeTexCoord")
    turn = N.new("ShaderNodeMapping")
    q = Vector(along).rotation_difference(Vector((1, 0, 0))).to_euler()
    turn.inputs["Rotation"].default_value, turn.inputs["Location"].default_value = q, (far, far * 0.7, far * 0.3)
    L.new(co.outputs["Object"], turn.inputs["Vector"])

    def noise(scale, detail, distortion=0.0):
        mp, n = N.new("ShaderNodeMapping"), N.new("ShaderNodeTexNoise")
        mp.inputs["Scale"].default_value = scale
        n.inputs["Scale"].default_value, n.inputs["Detail"].default_value, n.inputs["Distortion"].default_value = 1.0, detail, distortion
        L.new(turn.outputs["Vector"], mp.inputs["Vector"]); L.new(mp.outputs["Vector"], n.inputs["Vector"])
        return n.outputs["Fac"]

    rings, pores = noise((0.0035, 0.075, 0.075), 3, 0.6), noise((0.03, 1.1, 1.1), 4)
    wave = N.new("ShaderNodeMath"); wave.operation, wave.inputs[1].default_value = "MULTIPLY", 34
    sine = N.new("ShaderNodeMath"); sine.operation = "SINE"
    mix = N.new("ShaderNodeMath"); mix.operation, mix.inputs[1].default_value, mix.inputs[2].default_value = "MULTIPLY_ADD", 0.16, 0.0
    add = N.new("ShaderNodeMath"); add.operation = "ADD"
    L.new(rings, wave.inputs[0]); L.new(wave.outputs[0], sine.inputs[0]); L.new(sine.outputs[0], mix.inputs[0]); L.new(mix.outputs[0], add.inputs[0]); L.new(pores, add.inputs[1])
    ramp = N.new("ShaderNodeValToRGB")
    for e, p, c in zip(ramp.color_ramp.elements, (0.28, 0.72), (dark, light)):
        e.position, e.color = p, (*c, 1)
    L.new(add.outputs[0], ramp.inputs["Fac"])
    L.new(ramp.outputs["Color"], N["Principled BSDF"].inputs["Base Color"])
    N["Principled BSDF"].inputs["Specular IOR Level"].default_value = 0.3
    return m


CEDAR = ((0.27, 0.125, 0.052), (0.47, 0.25, 0.115))
up, deep = (0, 0, 1), (0, 1, 0)
front_wood, back_wood = wood("front", *CEDAR, up, 0), wood("back", *CEDAR, up, 410)
right_wood, left_wood = wood("right wing", (0.14, 0.05, 0.018), (0.25, 0.10, 0.036), deep, 930), wood("left wing", (0.14, 0.05, 0.018), (0.25, 0.10, 0.036), deep, 1700)
tray_wood = wood("tray", *CEDAR, deep, 2600)
red = wood("breast", (0.30, 0.022, 0.008), (0.45, 0.048, 0.014), up, 3300, 0.5)
black = material("eye", (0.006, 0.005, 0.005), 0.12)
horn = wood("pole", (0.10, 0.05, 0.02), (0.20, 0.105, 0.045), deep, 4100, 0.45)
acrylic = material("acrylic", (0.90, 0.98, 0.97), 0.02, Transmission_Weight=1.0, IOR=1.2)
rope = material("cord", (0.33, 0.23, 0.13), 0.95)

# ---- the parts ----
flat = lambda x, y: np.full(np.shape(x), -T)
inside, front, back = read("1-panel-inside"), read("2-front-robin"), read("3-back-wreath")
cut_inside = surface(inside)
under = lambda x, y: -T - cut_inside(x, 200 - y)  # the board was turned over about its length
breast = outline(front, "Red breast")
eyes = [outline(front, "Eye, left"), outline(front, "Eye, right")] if a.view != "back" else []
cut_front = surface(front, lambda o: o["p"]["type"] not in ("inlay", "plug"))
apart = a.view == "parts"


def face(x, y, z):
    m = np.where(shapely.contains_xy(breast, x, y), 1, 0)
    for e in eyes:
        m = np.where(shapely.contains_xy(e, x, y) & (z < -0.12), 2, m)
    return m


gap = 95 if apart else 0
f_at = lambda x, y, z: (100 - y, -T - z - gap, x - 14)
b_at = lambda x, y, z: (y - 100, LONG + T + z + gap, x - 14)
board("front", outline(front, "Robin"), cut_front, under, f_at, [front_wood, red, black], face)
board("back", outline(back, "Robin"), surface(back), under, b_at, [back_wood])


def wing(name, side, material, slide):
    p = read(name)
    shape = outline(p, "Wing")
    x0, y0 = shape.bounds[:2]
    # the lowest point of the eave is the zero of V
    def at(x, y, z):
        u, b, h = x - x0 - TONGUE, EAVE + y - y0 + slide, APEX / R2 + T + z
        return side * (h - b) / R2, (u if side > 0 else LONG - u), (h + b) / R2
    if apart:
        base = at
        at = lambda x, y, z: (lambda q: (q[0] + side * 62, q[1], q[2] + 62))(base(x, y, z))
    board(name, shape, surface(p), flat, at, [material])


wing("4-wing-right", 1, right_wood, 62 if a.view == "open" else 0)
wing("5-wing-left", -1, left_wood, 0)
tray = read("6-tray")
drop = 60 if apart else 0
board("tray", outline(tray, "Tray"), surface(tray), flat, lambda x, y, z: (100 - y, x - 150 + LONG / 2, TRAY_TOP + z - drop), [tray_wood])


def solid(name, shape, thick, matrix, material):
    """A flat plate."""
    ring = list(shape.exterior.coords)[:-1]
    n = len(ring)
    me = bpy.data.meshes.new(name)
    me.from_pydata([(x, y, 0) for x, y in ring] + [(x, y, thick) for x, y in ring], [], [tuple(range(n))[::-1], tuple(range(n, 2 * n))] + [(i, (i + 1) % n, n + (i + 1) % n, n + i) for i in range(n)])
    me.materials.append(material)
    o = bpy.data.objects.new(name, me)
    o.matrix_world = matrix
    link(o)


pane = outline(read("7-panes"), "Pane 1")
pw = pane.bounds[2] - pane.bounds[0]
pane = shapely.affinity.translate(pane, -pane.bounds[0], -pane.bounds[1])
l = math.hypot(LEAN, 1)
for side in (1, -1):
    way, out = Vector((side * LEAN / l, 0, 1 / l)), Vector((side / l, 0, -LEAN / l))
    at = Vector((side * (FOOT[0] - PANE), (LONG - pw) / 2, FOOT[1])) + (Vector((side * 25, 0, 40)) if apart else Vector())
    m = Matrix(((0, way.x, out.x, at.x), (1, way.y, out.y, at.y), (0, way.z, out.z, at.z), (0, 0, 0, 1)))
    solid("pane", pane, PANE, m, acrylic)


def turned(profile, base, axis, material, n=48):
    """A turned rod: `profile` is (distance along the axis, radius)."""
    q = Vector((0, 0, 1)).rotation_difference(Vector(axis))
    verts, faces = [], []
    for z, r in profile:
        verts += [Vector(base) + q @ Vector((r * math.cos(2 * math.pi * i / n), r * math.sin(2 * math.pi * i / n), z)) for i in range(n)]
    for k in range(len(profile) - 1):
        faces += [(k * n + i, k * n + (i + 1) % n, (k + 1) * n + (i + 1) % n, (k + 1) * n + i) for i in range(n)]
    faces += [tuple(range(n))[::-1], tuple(range(len(verts) - n, len(verts)))]
    me = bpy.data.meshes.new("rod")
    me.from_pydata(verts, [], faces)
    me.materials.append(material)
    for p in me.polygons:
        p.use_smooth = len(p.vertices) == 4
    link(bpy.data.objects.new("rod", me))


beak = [(-23, 0.5), (-22.3, 1.3), (-18, 2.9), (-10, 4.9), (-3, 5.9), (0, 6.0), (LONG + 2 * T, 6.0)]
turned(beak, (0, -T, BEAK), (0, 1, 0), horn)


def cord(points, r=1.3):
    c = bpy.data.curves.new("cord", "CURVE")
    c.dimensions, c.bevel_depth, c.bevel_resolution = "3D", r, 4
    s = c.splines.new("POLY")
    s.points.add(len(points) - 1)
    for p, q in zip(s.points, points):
        p.co = (*q, 1)
    c.materials.append(rope)
    link(bpy.data.objects.new("cord", c))


def ball(at, r, material):
    bpy.ops.mesh.primitive_uv_sphere_add(segments=24, ring_count=14, radius=r, location=at)
    bpy.context.object.data.materials.append(material)
    for p in bpy.context.object.data.polygons:
        p.use_smooth = True


if not apart:
    ring = Vector((0, LONG / 2, CORD + 190))
    for y, s in ((-T, 1), (LONG + T, -1)):
        cord([(0, y + s * 3, CORD), (0, y + s * T, CORD), tuple(ring)])
        ball((0, y + s * 2.6, CORD), 3.4, rope)
    cord([tuple(ring), tuple(ring + Vector((0, 0, 600)))])
    ball(tuple(ring), 4, rope)

    # sunflower seed: in the hopper, and spread as it runs out below the panes
    me = bpy.data.meshes.new("seed")
    rings, n = [(-5.2, 0.3), (-4, 1.6), (-1.5, 2.8), (1, 2.9), (3.2, 1.9), (5, 0.4)], 10
    me.from_pydata([(z, r * math.cos(2 * math.pi * i / n), 0.62 * r * math.sin(2 * math.pi * i / n)) for z, r in rings for i in range(n)], [],
                   [(k * n + i, k * n + (i + 1) % n, k * n + n + (i + 1) % n, k * n + n + i) for k in range(5) for i in range(n)])
    for p in me.polygons:
        p.use_smooth = True
    coat = [material("seed", c, 0.45) for c in ((0.012, 0.011, 0.012), (0.05, 0.045, 0.042), (0.30, 0.26, 0.21))]
    kinds = []
    for c in coat:
        k = me.copy()
        k.materials.append(c)
        kinds.append(k)

    def seed(x, y, z, lie):
        o = bpy.data.objects.new("seed", random.choices(kinds, (6, 3, 1))[0])
        tip = 0.35 if lie else 1.4
        o.matrix_world = Matrix.Translation((x, y, z)) @ Matrix.Rotation(random.uniform(-tip, tip), 4, "X") @ Matrix.Rotation(random.uniform(0, 6.3), 4, "Z") @ Matrix.Rotation(random.uniform(-tip, tip), 4, "Y")
        link(o)

    level = 126
    for _ in range(5200):
        z, y = random.uniform(48, level), random.uniform(3, LONG - 3)
        half = FOOT[0] - PANE - 3 + max(0, z - FOOT[1]) * LEAN
        near = half - abs(random.gauss(0, 5))
        x = random.choice((-1, 1)) * near if z < level - 6 else random.uniform(-half, half)
        seed(x, y, z, False)
    for _ in range(2600):
        side, d = random.choice((-1, 1)), random.random() ** 0.7
        x = 28 + 34 * d
        top = max(41, 57 - 0.52 * (x - 28))
        seed(side * x, random.uniform(14, LONG - 14), random.uniform(max(41, top - 5), top), True)
    for _ in range(110):
        seed(random.choice((-1, 1)) * random.uniform(55, 76), random.uniform(14, LONG - 14), 40.6, True)

# ---- the picture ----
aim = {"front": (4, 95, 144), "back": (0, 125, 144), "open": (10, 100, 160), "parts": (0, LONG / 2, 114)}[a.view]
eye = {"front": (560, -900, 330), "back": (-520, 1130, 300), "open": (760, -760, 520), "parts": (900, -1000, 560)}[a.view]
aim, eye = Vector(aim), Vector(eye)
lens, ratio = {"front": (84, 0.8), "back": (84, 0.8), "open": (78, 0.8), "parts": (92, 0.8)}[a.view]
toward = (aim - eye).normalized()

leaves = bpy.data.materials.new("garden")
leaves.use_nodes = True
N, L = leaves.node_tree.nodes, leaves.node_tree.links
N.clear()
co, nz, ramp, em, out = (N.new(k) for k in ("ShaderNodeTexCoord", "ShaderNodeTexNoise", "ShaderNodeValToRGB", "ShaderNodeEmission", "ShaderNodeOutputMaterial"))
nz.inputs["Scale"].default_value, nz.inputs["Detail"].default_value = 5.0, 1.2
ramp.color_ramp.elements[0].position, ramp.color_ramp.elements[0].color = 0.36, (0.035, 0.075, 0.03, 1)
ramp.color_ramp.elements[1].position, ramp.color_ramp.elements[1].color = 0.74, (0.42, 0.50, 0.24, 1)
ramp.color_ramp.elements.new(0.54).color = (0.12, 0.20, 0.075, 1)
em.inputs["Strength"].default_value = 0.85
L.new(co.outputs["UV"], nz.inputs["Vector"]); L.new(nz.outputs["Fac"], ramp.inputs["Fac"]); L.new(ramp.outputs["Color"], em.inputs["Color"]); L.new(em.outputs[0], out.inputs["Surface"])
if apart:
    leaves = material("paper", (0.90, 0.86, 0.78), 0.9)
bpy.ops.mesh.primitive_plane_add(size=9000, location=aim + toward * 2400)
wall = bpy.context.object
wall.rotation_euler = toward.to_track_quat("Z", "Y").to_euler()
wall.data.materials.append(leaves)
wall.visible_diffuse = wall.visible_shadow = False


def light(at, size, power, colour):
    lamp = bpy.data.lights.new("lamp", "AREA")
    lamp.size, lamp.energy, lamp.color = size, power * 1e6, colour
    o = bpy.data.objects.new("lamp", lamp)
    o.location = at
    o.rotation_euler = (aim - Vector(at)).to_track_quat("-Z", "Y").to_euler()
    link(o)


right = toward.cross(Vector((0, 0, 1))).normalized()
light(aim - toward * 350 - right * 1000 + Vector((0, 0, 620)), 170, 36, (1, 0.90, 0.76))
light(aim - toward * 900 + right * 800 + Vector((0, 0, 200)), 900, 5, (0.84, 0.92, 1))
light(aim + toward * 700 + right * 500 + Vector((0, 0, 900)), 300, 26, (1, 0.95, 0.85))
world = bpy.data.worlds.new("world")
world.use_nodes = True
world.node_tree.nodes["Background"].inputs[0].default_value, world.node_tree.nodes["Background"].inputs[1].default_value = (0.74, 0.82, 0.88, 1), 0.45
scene.world = world
cam = bpy.data.cameras.new("cam")
cam.lens, cam.clip_end = lens, 1e5
view = bpy.data.objects.new("cam", cam)
view.location, view.rotation_euler = eye, toward.to_track_quat("-Z", "Y").to_euler()
link(view)
scene.camera = view
scene.render.engine = "CYCLES"
scene.cycles.device, scene.cycles.samples, scene.cycles.use_denoising = "CPU", a.samples, True
scene.view_settings.view_transform, scene.view_settings.look = "AgX", "AgX - Medium High Contrast"
scene.render.resolution_x, scene.render.resolution_y = a.width, round(a.width * ratio)
scene.render.image_settings.file_format, scene.render.image_settings.quality = "JPEG", 90
scene.render.filepath = os.path.abspath(a.out)
bpy.ops.render.render(write_still=True)
