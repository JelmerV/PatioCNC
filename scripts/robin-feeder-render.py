#!/usr/bin/env python3
"""Pictures of the robin feeder (Blender's Cycles, on the CPU). Every wooden part is the simulated cut of the project,
website/gallery/robin-feeder.patio: the top of the board after the G-code was replayed, trimmed to the outline and put in its place.
The breast is the red wood, or in the view `painted` the bare pocket with paint in it. The wood grain, the colours, the seed and the
cord are for the picture. They are renders: say so where they are shown.
  cargo build --example heightmap
  pip install bpy numpy shapely    # Blender as a module; the wheel must match your Python
  scripts/robin-feeder-render.py out.jpg [--view front|painted|back|parts|board] [--samples 96] [--width 1600] [--project file]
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
ap.add_argument("--view", default="front", choices=["front", "painted", "back", "parts", "board"])
ap.add_argument("--samples", type=int, default=96)
ap.add_argument("--width", type=int, default=1600)
ap.add_argument("--project")
a = ap.parse_args()
root = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
random.seed(4)

# the feeder, as in examples/robin_feeder/design.rs and build.rs
T, LONG, APEX, TRAY_TOP, TOE, BEAM, BEAK, CORD, POCKET, EAVE_AT = 12.0, 190.0, 240.0, 38.0, 15.0, 215.7, 26.0, 286.0, 2.5, 116.0
R2 = math.sqrt(2)
EAVE = APEX / R2 - EAVE_AT * R2
TRAY_AT, RING_AT, BEAM_AT = (16, 308), (277, 308), (16, 606)  # where the frame of the feeder lies on the board
FRONT_AT, BACK_AT = (16, 109), (333, 109)
file = a.project or os.path.join(root, "website", "gallery", "robin-feeder.patio")
with open(file, encoding="utf-8") as f:
    project = json.load(f)


def outline(name):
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
        if g[0] == "L":
            pts.append(at)
            at = g[1:3]
            continue
        c1, c2, to = g[1:3], g[3:5], g[5:7]
        for k in range(40):
            t, u = k / 40, 1 - k / 40
            pts.append(tuple(u**3 * at[i] + 3 * u * u * t * c1[i] + 3 * u * t * t * c2[i] + t**3 * to[i] for i in (0, 1)))
        at = to
    return Polygon(pts)


def surface():
    """The simulated top of the board as a function: 0 at the top, negative where it is cut."""
    with tempfile.TemporaryDirectory() as tmp:
        hm = os.path.join(tmp, "a.hm")
        subprocess.run([os.path.join(root, "target", "debug", "examples", "heightmap"), file, hm, "9"], check=True, stdout=subprocess.DEVNULL)
        with open(hm, "rb") as f:
            h = json.loads(f.readline())
            z = np.frombuffer(f.read(), "<f4").reshape(h["ny"], h["nx"])

    def at(x, y):
        # between the four heights around the point, so carved slopes are smooth; at a straight wall the nearest one
        u, v = np.clip((x - h["ox"]) / h["cell"], 0, h["nx"] - 1.001), np.clip((y - h["oy"]) / h["cell"], 0, h["ny"] - 1.001)
        i, j = u.astype(int), v.astype(int)
        q = np.stack([z[j, i], z[j, i + 1], z[j + 1, i], z[j + 1, i + 1]])
        u, v = u - i, v - j
        near = np.where(v < 0.5, np.where(u < 0.5, q[0], q[1]), np.where(u < 0.5, q[2], q[3]))
        mean = (q[0] * (1 - u) + q[1] * u) * (1 - v) + (q[2] * (1 - u) + q[3] * u) * v
        return np.where(np.ptp(q, axis=0) > 1, near, mean)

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
    edge = shape.boundary
    pts = shapely.points(X[rim], Y[rim])
    on = shapely.line_interpolate_point(edge, shapely.line_locate_point(edge, pts))
    ox, oy = shapely.get_x(on), shapely.get_y(on)
    inner = shape.buffer(-0.45).boundary if shape.buffer(-0.45).geom_type == "Polygon" else edge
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
tray_wood, board_wood = wood("tray", *CEDAR, deep, 2600), wood("board", *CEDAR, (1, 0, 0), 5200)
red = wood("breast", (0.30, 0.022, 0.008), (0.45, 0.048, 0.014), up, 3300, 0.5)
paint = material("paint", (0.42, 0.035, 0.012), 0.45)
black = material("eye", (0.006, 0.005, 0.005), 0.12)
horn = wood("beam", (0.10, 0.05, 0.02), (0.20, 0.105, 0.045), deep, 4100, 0.45)
rope = material("cord", (0.33, 0.23, 0.13), 0.95)

# ---- the parts ----
flat = lambda x, y: np.full(np.shape(x), -T)
cut = surface()
apart, sheet = a.view == "parts", a.view == "board"
eyes = shapely.union_all([outline("Eye, left"), outline("Eye, right")])
glints = shapely.union_all([outline("Glint, left"), outline("Glint, right")])
breast = outline("Red breast").difference(eyes).difference(outline("Collar of the beak"))
level = lambda x, y: np.where(shapely.contains_xy(breast, x, y), 0, cut(x, y))  # with the red wood in the pocket


def face(x, y, z):
    m = np.where(shapely.contains_xy(breast, x, y) & (not apart), 1, 0)
    return np.where(shapely.contains_xy(eyes, x, y) & ~shapely.contains_xy(glints, x, y), 2, m)


def wing(name, side, material):
    shape = outline(name)
    x0, y0 = shape.bounds[:2]
    out = 62 if apart else 0

    def at(x, y, z):
        u, b, h = x - x0 - T, y - y0 + EAVE, APEX / R2 + T + z
        b = np.minimum(b, h)  # the maker saws 45° off the underside at the ridge
        return side * ((h - b) / R2 + out), (u if side > 0 else LONG - u), (h + b) / R2 + out

    board(name, shape, cut, flat, at, [material])


if sheet:
    W, H = project["data"]["stock"]["w"], project["data"]["stock"]["h"]
    whole = Polygon([(0, 0), (W, 0), (W, H), (0, H)])
    board("board", whole, cut, flat, lambda x, y, z: (x - W / 2, y - H / 2, z), [board_wood], step=0.4)
else:
    gap, drop = (95, 60) if apart else (0, 0)
    out = lambda far: lambda x, y, z: (FRONT_AT[1] - y, -T - z - far, x - FRONT_AT[0])
    board("front", outline("Robin, front"), level if a.view in ("front", "back") else cut, flat, out(gap), [front_wood, paint if a.view == "painted" else red, black], face)
    if apart:
        board("breast", breast, lambda x, y: np.zeros(np.shape(x)), lambda x, y: np.full(np.shape(x), -POCKET), out(gap + 55), [red])
    board("back", outline("Robin, back"), cut, flat, lambda x, y, z: (y - BACK_AT[1], LONG + T + z + gap, x - BACK_AT[0]), [back_wood])
    wing("Right wing", 1, right_wood)
    wing("Left wing", -1, left_wood)
    board("tray", outline("Tray"), cut, flat, lambda x, y, z: (TRAY_AT[1] - y, x - TRAY_AT[0] - T - TOE, TRAY_TOP + z - drop), [tray_wood])
    board("ring", outline("Ring").difference(outline("Ring, inside")), cut, flat, lambda x, y, z: (RING_AT[1] - y, x - RING_AT[0], TRAY_TOP + T + z - drop * 0.45), [tray_wood])
    board("beam", outline("Beam with the beak"), cut, flat, lambda x, y, z: (z + T / 2, x - BEAM_AT[0] - BEAK - T, BEAM + y - BEAM_AT[1]), [horn])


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


if not (apart or sheet):
    ring = Vector((0, LONG / 2, CORD + 190))
    for y, s in ((-T, 1), (LONG + T, -1)):
        cord([(0, y + s * 3, CORD), (0, y + s * T, CORD), tuple(ring)])
        ball((0, y + s * 2.6, CORD), 3.4, rope)
    cord([tuple(ring), tuple(ring + Vector((0, 0, 600)))])
    ball(tuple(ring), 4, rope)

    # sunflower seed: a heap on the tray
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

    for _ in range(7500):
        x, y = random.uniform(-76, 76), random.uniform(12, LONG - 12)
        heap = 20 * (1 - (x / 80) ** 2) * (1 - (2 * y / LONG - 1) ** 4)
        seed(x, y, 33.5 + heap * random.random() ** 0.4, True)

# ---- the picture ----
aim = {"front": (4, 82, 156), "painted": (2, 0, 172), "back": (0, 108, 156), "parts": (0, LONG / 2 - 25, 122), "board": (0, 0, 0)}[a.view]
eye = {"front": (560, -900, 330), "painted": (420, -900, 330), "back": (-520, 1100, 300), "parts": (900, -1000, 560), "board": (0, -560, 1500)}[a.view]
aim, eye = Vector(aim), Vector(eye)
lens, ratio = {"front": (78, 0.8), "painted": (116, 0.8), "back": (78, 0.8), "parts": (76, 0.8), "board": (74, 0.96)}[a.view]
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
if apart or sheet:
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
