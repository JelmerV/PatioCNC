#!/usr/bin/env python3
"""The pictures of the gallery's smaller projects, website/gallery/<id>.jpg: each as the finished piece (Blender's Cycles, on the CPU).
Every wooden part is the simulated cut of the published project: the top of the board after the G-code was replayed, trimmed to the
outline and put in its place. An inlay is filled with the other wood, a carving may be painted, and the phone, the pencil and the
resin are for the picture. They are renders: say so where they are shown. (The two holders: scripts/gallery-assembled.)
  cargo build --example heightmap
  pip install bpy numpy shapely    # Blender as a module; the wheel must match your Python
  scripts/gallery-cards.py [id ...] [--out website/gallery] [--samples 24] [--width 1200]
"""
import argparse, json, math, os, subprocess, tempfile
import bpy
import numpy as np
import shapely
from bpy_extras.object_utils import world_to_camera_view
from mathutils import Matrix, Vector
from shapely.geometry import Point, Polygon

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
ap.add_argument("ids", nargs="*")
ap.add_argument("--out", default=os.path.join(ROOT, "website", "gallery"))
ap.add_argument("--projects", default=os.path.join(ROOT, "website", "gallery"))
ap.add_argument("--samples", type=int, default=24)
ap.add_argument("--width", type=int, default=1200)
a = ap.parse_args()


# ---- the project ----
class Project:
    """The drawing by name and operation, and the simulated top of the board."""

    def __init__(self, name, cells):
        self.file = os.path.join(a.projects, f"{name}.project.json")
        with open(self.file, encoding="utf-8") as f:
            self.d = json.load(f)["data"]
        self.t = self.d["stock"]["t"]
        self.kind = {o["id"]: o["p"] for o in self.d["ops"]}
        with tempfile.TemporaryDirectory() as tmp:
            hm = os.path.join(tmp, "a.hm")
            tool = os.path.join(ROOT, "target", "debug", "examples", "heightmap")
            subprocess.run([tool, self.file, hm, str(cells)], check=True, stdout=subprocess.DEVNULL)
            with open(hm, "rb") as f:
                h = json.loads(f.readline())
                self.z = np.frombuffer(f.read(), "<f4").reshape(h["ny"], h["nx"])
        self.h = h

    def top(self, x, y):
        """The height of the cut at points of the sheet, between the grid's points: 0 is the uncut top."""
        h, z = self.h, self.z
        u = np.clip((x - h["ox"]) / h["cell"], 0, h["nx"] - 1.001)
        v = np.clip((y - h["oy"]) / h["cell"], 0, h["ny"] - 1.001)
        i, j = u.astype(int), v.astype(int)
        fx, fy = u - i, v - j
        return (z[j, i] * (1 - fx) + z[j, i + 1] * fx) * (1 - fy) + (z[j + 1, i] * (1 - fx) + z[j + 1, i + 1] * fx) * fy

    def ops_of(self, l):
        op = l.get("op") or l.get("ops") or []
        return op if isinstance(op, list) else [op]

    def shapes(self, *types, through=False):
        """(name, polygon) of the shapes that operations of these types cut."""
        out = []
        for l in self.d["loops"]:
            for o in self.ops_of(l):
                p = self.kind.get(o)
                if p and p["type"] in types and (not through or p["depth"] >= self.t):
                    out.append((l.get("name") or "", polygon(l)))
        return out

    def parts(self):
        """The parts that are cut out, by name, with the openings that go through them."""
        cut = self.shapes("outside")
        outer = [(n, s) for n, s in cut if not any(o is not s and o.contains(s) for _, o in cut)]
        holes = [s for _, s in cut if any(o is not s and o.contains(s) for _, o in cut)]
        holes += [s.buffer(-3).buffer(3) for _, s in self.shapes("pocket", through=True)]
        holes = shapely.union_all(holes)
        return {n or f"part {i}": s.difference(holes) for i, (n, s) in enumerate(outer)}


def polygon(l):
    if l.get("pts"):
        p = l["pts"]
        return Polygon([(x / 1000, y / 1000) for x, y in zip(p[::2], p[1::2])])
    raise SystemExit("a curve that this script does not read cuts a part out")


# ---- meshes ----
def mesh(name, verts, quads, material, attributes=None, smooth=False):
    me = bpy.data.meshes.new(name)
    me.vertices.add(len(verts))
    me.vertices.foreach_set("co", np.asarray(verts, "f4").ravel())
    q = np.asarray(quads, "i4")
    me.loops.add(q.size)
    me.loops.foreach_set("vertex_index", q.ravel())
    me.polygons.add(len(q))
    me.polygons.foreach_set("loop_start", np.arange(0, q.size, 4, dtype="i4"))
    for key, value in (attributes or {}).items():
        me.attributes.new(key, "FLOAT", "POINT").data.foreach_set("value", np.asarray(value, "f4"))
    me.update(calc_edges=True)
    me.polygons.foreach_set("use_smooth", np.full(len(q), smooth))
    me.materials.append(material)
    o = bpy.data.objects.new(name, me)
    bpy.context.scene.collection.objects.link(o)
    return o


def board(p, name, shape, place, material, step, fill=None, paint=None):
    """The part `shape` of the sheet, put where `place` says. `fill` is flush with another wood, `paint` marks cuts with paint in them."""
    x0, y0, x1, y1 = shape.bounds
    X, Y = np.meshgrid(np.arange(x0 - step, x1 + 2 * step, step), np.arange(y0 - step, y1 + 2 * step, step))
    shapely.prepare(shape)
    inside = shapely.contains_xy(shape, X, Y)
    pad = np.pad(inside, 1)
    full = np.logical_and.reduce([pad[1 + i : pad.shape[0] - 1 + i, 1 + j : pad.shape[1] - 1 + j] for i in (-1, 0, 1) for j in (-1, 0, 1)])
    # the points along the rim move onto the outline and take the height a little inside it
    rim = inside & ~full
    px, py, sx, sy = X.copy(), Y.copy(), X.copy(), Y.copy()
    pts = shapely.points(X[rim], Y[rim])
    lines = shapely.shortest_line(pts, shape.boundary)
    ends = shapely.get_coordinates(lines).reshape(-1, 2, 2)
    on, away = ends[:, 1], ends[:, 0] - ends[:, 1]
    away /= np.maximum(np.hypot(*away.T), 1e-6)[:, None]
    px[rim], py[rim] = on.T
    sx[rim], sy[rim] = (on + away * 0.25).T
    hi = np.minimum(p.top(sx, sy), 0)
    kind = np.zeros_like(hi)
    if fill is not None:
        shapely.prepare(fill)
        m = shapely.contains_xy(fill, X, Y)
        hi[m], kind[m] = 0, 1
    if paint is not None:
        kind[(hi < paint) & (kind == 0) & full] = 2
    lo = np.full_like(hi, -p.t)
    solid = inside & (hi - lo > 0.05)
    cell = solid[:-1, :-1] & solid[1:, :-1] & solid[:-1, 1:] & solid[1:, 1:]
    used = np.zeros_like(solid)
    for i in (0, 1):
        for j in (0, 1):
            used[i : used.shape[0] - 1 + i, j : used.shape[1] - 1 + j] |= cell
    n = int(used.sum())
    index = np.full(solid.shape, -1)
    index[used] = np.arange(n)
    at = lambda z: np.stack(np.broadcast_arrays(*place(px[used], py[used], z[used])), axis=1)
    A, B, C, D = index[:-1, :-1][cell], index[:-1, 1:][cell], index[1:, 1:][cell], index[1:, :-1][cell]
    top_v, low_v = at(hi), at(lo)
    faces = [np.stack([A, B, C, D], 1), np.stack([D, C, B, A], 1) + n]
    pc = np.pad(cell, 1)
    walls = []
    for (di, dj), (s, q) in {(-1, 0): ((0, 0), (0, 1)), (1, 0): ((1, 1), (1, 0)), (0, -1): ((1, 0), (0, 0)), (0, 1): ((0, 1), (1, 1))}.items():
        j, i = np.nonzero(cell & ~pc[1 + di : pc.shape[0] - 1 + di, 1 + dj : pc.shape[1] - 1 + dj])
        u, v = index[j + s[0], i + s[1]], index[j + q[0], i + q[1]]
        walls.append(np.stack([u, u + n, v + n, v], 1))
    # the walls have points of their own, so their shading does not run into the faces
    w = np.concatenate(walls) + 2 * n
    k = kind[used]
    wall = np.zeros(2 * n)
    attributes = {
        "kind": np.concatenate([k, k * 0, wall]),
        "deep": np.concatenate([hi[used], lo[used], hi[used], lo[used]]) / p.t,
        "wall": np.concatenate([wall, wall + 1]),
    }
    o = mesh(name, np.concatenate([top_v, low_v, top_v, low_v]), np.concatenate([*faces, w]), material, attributes)
    return o


# ---- materials ----
def material(name, color, rough=0.5, **more):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    b = m.node_tree.nodes["Principled BSDF"]
    b.inputs["Base Color"].default_value, b.inputs["Roughness"].default_value = (*color, 1), rough
    for k, v in more.items():
        b.inputs[k.replace("_", " ")].default_value = v
    return m


WOODS = {
    "oak": ((0.30, 0.165, 0.07), (0.50, 0.31, 0.155)),
    "beech": ((0.45, 0.26, 0.135), (0.62, 0.40, 0.225)),
    "maple": ((0.58, 0.40, 0.22), (0.74, 0.55, 0.34)),
    "walnut": ((0.050, 0.021, 0.010), (0.155, 0.072, 0.035)),
    "birch": ((0.56, 0.40, 0.23), (0.72, 0.55, 0.35)),
}


def wood(species, along=(1, 0, 0), far=0.0, other="maple", paint=(0.80, 0.74, 0.62), layers=0):
    """Wood with its grain along one axis of the picture; `other` fills the inlays; plywood shows its layers on the edges."""
    m = material(species, (1, 1, 1), 0.55)
    N, L = m.node_tree.nodes, m.node_tree.links
    b = N["Principled BSDF"]
    b.inputs["Specular IOR Level"].default_value = 0.3
    co, turn = N.new("ShaderNodeTexCoord"), N.new("ShaderNodeMapping")
    turn.inputs["Rotation"].default_value = Vector(along).rotation_difference(Vector((1, 0, 0))).to_euler()
    turn.inputs["Location"].default_value = (far, far * 0.7, far * 0.3)
    L.new(co.outputs["Object"], turn.inputs["Vector"])

    def node(kind, op=None, **inputs):
        n = N.new(kind)
        if op:
            n.operation = op
        for k, v in inputs.items():
            i = int(k[1:])
            if isinstance(v, (int, float)):
                n.inputs[i].default_value = v
            else:
                L.new(v, n.inputs[i])
        return n

    def noise(scale, detail, distortion=0.0):
        mp, n = N.new("ShaderNodeMapping"), N.new("ShaderNodeTexNoise")
        mp.inputs["Scale"].default_value = scale
        n.inputs["Scale"].default_value, n.inputs["Detail"].default_value, n.inputs["Distortion"].default_value = 1.0, detail, distortion
        L.new(turn.outputs["Vector"], mp.inputs["Vector"])
        L.new(mp.outputs["Vector"], n.inputs["Vector"])
        return n.outputs["Fac"]

    rings, pores = noise((0.0035, 0.06, 0.06), 3, 0.6), noise((0.03, 1.1, 1.1), 4)
    sine = node("ShaderNodeMath", "SINE", _0=node("ShaderNodeMath", "MULTIPLY", _0=rings, _1=30.0).outputs[0])
    grain = node("ShaderNodeMath", "ADD", _0=node("ShaderNodeMath", "MULTIPLY", _0=sine.outputs[0], _1=0.14).outputs[0], _1=pores).outputs[0]

    def tint(pair):
        ramp = N.new("ShaderNodeValToRGB")
        for e, at, c in zip(ramp.color_ramp.elements, (0.28, 0.72), pair):
            e.position, e.color = at, (*c, 1)
        L.new(grain, ramp.inputs["Fac"])
        return ramp.outputs["Color"]

    def mix(how, one, two):
        n = N.new("ShaderNodeMix")
        n.data_type = "RGBA"
        L.new(how, n.inputs["Factor"])
        L.new(one, n.inputs[6])
        if isinstance(two, tuple):
            n.inputs[7].default_value = (*two, 1)
        else:
            L.new(two, n.inputs[7])
        return n.outputs[2]

    def attribute(name):
        n = N.new("ShaderNodeAttribute")
        n.attribute_name = name
        return n.outputs["Fac"]

    color = tint(WOODS[species])
    kind = attribute("kind")
    one = node("ShaderNodeMath", "COMPARE", _0=kind, _1=1.0, _2=0.45).outputs[0]
    two = node("ShaderNodeMath", "GREATER_THAN", _0=kind, _1=1.5).outputs[0]
    color = mix(two, mix(one, color, tint(WOODS[other])), paint)
    if layers:
        turns = node("ShaderNodeMath", "MULTIPLY", _0=attribute("deep"), _1=layers * math.pi)
        wave = node("ShaderNodeMath", "GREATER_THAN", _0=node("ShaderNodeMath", "SINE", _0=turns.outputs[0]).outputs[0], _1=0.0)
        edge = node("ShaderNodeMath", "MULTIPLY", _0=wave.outputs[0], _1=attribute("wall"))
        color = mix(edge.outputs[0], color, (0.34, 0.20, 0.10))
    L.new(color, b.inputs["Base Color"])
    return m


# ---- things for the picture ----
def slab(size, r, at, material, edge=0.8):
    """A rounded box: `at` is a matrix that takes its lower left bottom corner to its place."""
    w, h, t = size
    pts = np.array(shapely.box(r, r, w - r, h - r).buffer(r, 16).exterior.coords[:-1])
    inner = np.array([(min(max(x, edge), w - edge), min(max(y, edge), h - edge)) for x, y in pts])
    rows = [np.c_[inner, np.zeros(len(pts))], np.c_[pts, np.full(len(pts), edge)], np.c_[pts, np.full(len(pts), t - edge)], np.c_[inner, np.full(len(pts), t)]]
    n = len(pts)
    me = bpy.data.meshes.new("slab")
    faces = [(k * n + i, k * n + (i + 1) % n, (k + 1) * n + (i + 1) % n, (k + 1) * n + i) for k in range(3) for i in range(n)]
    me.from_pydata([tuple(v) for v in np.concatenate(rows)], [], faces + [tuple(range(3 * n, 4 * n)), tuple(reversed(range(n)))])
    me.materials.append(material)
    o = bpy.data.objects.new("slab", me)
    o.matrix_world = at
    bpy.context.scene.collection.objects.link(o)
    return o


def phone(at):
    """A phone of 72 x 150 x 8 mm, its back lower left corner at the origin of `at`, the screen up."""
    body = slab((72, 150, 8), 9, at, material("phone", (0.02, 0.022, 0.026), 0.35))
    glass = slab((67, 145, 0.3), 7, at @ Matrix.Translation((2.5, 2.5, 7.9)), material("screen", (0.012, 0.03, 0.045), 0.08), 0.1)
    return [body, glass]


def pencil(at, length=172):
    paint, bare, lead = material("pencil", (0.55, 0.13, 0.03), 0.35), material("cedar", (0.62, 0.38, 0.2), 0.6), material("lead", (0.03, 0.03, 0.035), 0.4)
    made = []
    for r1, r2, x, long, m in ((3.6, 3.6, 0, length - 18, paint), (3.5, 0.9, length - 18, 14, bare), (0.9, 0.1, length - 4, 4, lead)):
        bpy.ops.mesh.primitive_cone_add(vertices=6 if m is paint else 24, radius1=r1, radius2=r2, depth=long)
        o = bpy.context.object
        o.matrix_world = at @ Matrix.Translation((x + long / 2, 0, 0)) @ Matrix.Rotation(math.pi / 2, 4, "Y")
        o.data.materials.append(m)
        made.append(o)
    return made


# ---- the projects ----
UP = (0, 0, 1)
flat_on = lambda p, at=(0, 0): lambda x, y, z: (x + at[0], y + at[1], z + p.t)


def upright(p, c, lean=0.0, y=0.0):
    """Hung on a wall behind it: the sheet's middle over the origin, its face to the viewer."""
    return lambda u, v, z: (u - c[0], y - z - p.t, v - c[1])


def middle(shape):
    x0, y0, x1, y1 = shape.bounds
    return (x0 + x1) / 2, (y0 + y1) / 2


def trivet(p):
    s, = p.parts().values()
    c = middle(s)
    board(p, "trivet", s, flat_on(p, (-c[0], -c[1])), wood("oak", (1, 0.12, 0), 40), 0.35)
    return dict(eye=(-0.35, -1, 0.95), light=1.0)


def tray(p):
    s, = p.parts().values()
    board(p, "tray", s, flat_on(p, (-130, -80)), wood("walnut", far=200), 0.35)
    floor = p.t - 9
    phone(Matrix.Translation((-108 + 9 + 150, -58 + 6, floor)) @ Matrix.Rotation(math.pi / 2, 4, "Z"))
    pencil(Matrix.Translation((-86, 46, floor + 3.2)))
    brass = [material("coin", c, 0.3, Metallic=1.0) for c in ((0.83, 0.55, 0.2), (0.72, 0.70, 0.66))]
    for x, y, z, r, k in ((88, -36, 0, 11.6, 0), (101, -20, 0, 12.8, 1), (92, -27, 2.0, 9.6, 0), (87, 4, 0, 11.6, 1)):
        bpy.ops.mesh.primitive_cylinder_add(vertices=64, radius=r, depth=2, location=(x, y, floor + 1 + z))
        bpy.context.object.data.materials.append(brass[k])
    return dict(eye=(-0.4, -1, 0.95), light=1.0)


# the same sizes as `stand` in examples/gallery/first.rs
STAND = dict(t=9.0, plates=(15.0, 76.0), bars=(16.0, 90.0), seat=(66.0, 36.0), lean=18.0)


def stand(p):
    parts = p.parts()
    at = STAND
    for i, (name, x) in enumerate(zip(("Side plate, left", "Side plate, right"), at["plates"])):
        s = parts[name]
        x0, y0 = s.bounds[:2]
        board(p, name, s, lambda u, v, z, x=x, x0=x0, y0=y0: (x - z, -(u - x0), v - y0), wood("birch", UP, 300 * i, layers=7), 0.25)
    for i, (name, y) in enumerate(zip(("Crossbar, rear", "Crossbar, front"), at["bars"])):
        s = parts[name]
        x0, y0 = s.bounds[:2]
        board(p, name, s, lambda u, v, z, y=y, x0=x0, y0=y0: (u - x0, -(y - z), v - y0), wood("birch", far=700 + 300 * i, layers=7), 0.25)
    lean = math.radians(at["lean"])
    seat = Matrix.Translation((14, -at["seat"][0], at["seat"][1])) @ Matrix.Rotation(math.pi / 2 - lean, 4, "X")
    phone(seat @ Matrix.Translation((0, 0, 0.1)))
    return dict(eye=(0.85, -1, 0.55), light=1.0)


def cutting(p):
    s, = p.parts().values()
    board(p, "board", s, flat_on(p, (-200, -145)), wood("beech", far=90), 0.22)
    return dict(eye=(-0.25, -1, 1.15), light=1.4)


def box(p):
    parts, t = p.parts(), p.t
    w, d = 220.0, 145.0
    gap = (w - 4 * t) / 3
    ends = {"Left end": 0.0, "Divider 1": t + gap, "Divider 2": 2 * (t + gap), "Right end": w - t}
    for i, (name, s) in enumerate(parts.items()):
        x0, y0, _, y1 = s.bounds
        if name == "Bottom":
            put, grain = (lambda u, v, z: (u - x0, v - y0, z + t)), (1, 0, 0)
        elif name in ("Front", "Back"):
            put = (lambda u, v, z: (u - x0, -z - t + t, v - y0)) if name == "Front" else (lambda u, v, z: (w - (u - x0), d + z, v - y0))
            grain = (1, 0, 0)
        else:
            x, up = ends[name], 0.0
            deep = s.bounds[2] - x0
            put = lambda u, v, z, x=x, up=up: ((x + t + z) if name == "Right end" else (x - z), (d - deep) / 2 + u - x0, v - y0 + up)
            grain = (0, 1, 0)
        board(p, name, s, put, wood("birch", grain, 400 * i, layers=5), 0.25)
    return dict(eye=(0.55, -1, 0.95), light=1.2)


def carved_sign(p):
    s, = p.parts().values()
    board(p, "sign", s, upright(p, middle(s)), wood("walnut", far=60), 0.16, paint=-0.12)
    return dict(eye=(-0.35, -1, 0.12), wall=True, light=1.1)


def diamond(p):
    s, = p.parts().values()
    logo = Polygon()
    for _, l in p.shapes("inlay"):
        logo = logo.symmetric_difference(l)
    board(p, "sign", s, upright(p, middle(s)), wood("walnut", far=800), 0.16, fill=logo)
    return dict(eye=(0.35, -1, 0.12), wall=True, light=1.0)


def coaster(p):
    s, = p.parts().values()
    star, = (l for _, l in p.shapes("inlay"))
    c = middle(s)
    turn = lambda deg, x, y, z0: lambda u, v, z: (
        x + (u - c[0]) * math.cos(math.radians(deg)) - (v - c[1]) * math.sin(math.radians(deg)),
        y + (u - c[0]) * math.sin(math.radians(deg)) + (v - c[1]) * math.cos(math.radians(deg)), z0 + z + p.t)
    for i, (deg, x, y, z0) in enumerate([(35, 58, 34, 0), (-20, 60, 32, p.t), (12, 58, 34, 2 * p.t), (-8, -52, -14, 0)]):
        board(p, f"coaster {i}", s, turn(deg, x, y, z0), wood("walnut", (1, 0.1 * i, 0), 300 * i), 0.2, fill=star)
    return dict(eye=(-0.25, -1, 0.95), light=0.8)


def sunburst(p):
    s, = p.parts().values()
    board(p, "panel", s, upright(p, middle(s)), wood("oak", UP, far=500), 0.25)
    return dict(eye=(-0.3, -1, 0.1), wall=True, light=1.0)


def landscape(p):
    s, = p.parts().values()
    c = middle(s)
    board(p, "land", s, flat_on(p, (-c[0], -c[1])), wood("maple", far=120), 0.25)
    # the resin fills the lake up to the height of its surface: 3 mm over the floor that is cut there
    level = float(p.top(np.array([c[0]]), np.array([c[1]]))[0]) + 3.0 + p.t
    water = material("resin", (0.004, 0.075, 0.19), 0.06, Coat_Weight=0.6)
    X, Y = np.meshgrid(np.arange(-68, 68.1, 0.5), np.arange(-68, 68.1, 0.5))
    near = np.hypot(X, Y) < 67
    dry = np.pad(p.top(X + c[0], Y + c[1]) + p.t > level + 0.5, 1)
    n = X.size
    index = np.arange(n).reshape(X.shape)
    cell = near[:-1, :-1] & near[1:, 1:]
    q = np.stack([index[:-1, :-1][cell], index[:-1, 1:][cell], index[1:, 1:][cell], index[1:, :-1][cell]], 1)
    del dry
    mesh("resin", np.stack([X.ravel(), Y.ravel(), np.full(n, level)], 1), q, water)
    return dict(eye=(-0.45, -1, 0.8), light=0.9)


def portrait(p):
    w, h = p.d["stock"]["w"], p.d["stock"]["h"]
    whole = shapely.box(0, 0, w, h)
    board(p, "portrait", whole, upright(p, (w / 2, h / 2)), wood("maple", UP, 60, paint=(0.055, 0.028, 0.014)), 0.13, paint=-0.1)
    return dict(eye=(-0.22, -1, 0.05), wall=True, light=0.9)


# id: how to put it together, and the millions of cells of the simulation
CARDS = {
    "honeycomb-trivet": (trivet, 4), "desk-tray": (tray, 6), "phone-stand": (stand, 8), "cutting-board": (cutting, 9),
    "finger-joint-box": (box, 9), "house-sign": (carved_sign, 12), "diamond-inlay-sign": (diamond, 12), "inlay-coaster": (coaster, 6),
    "sunburst-panel": (sunburst, 8), "landscape-relief": (landscape, 6), "photo-portrait": (portrait, 12),
}


def picture(name):
    make, cells = CARDS[name]
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    view = make(Project(name, cells))
    bpy.context.view_layer.update()
    corners = [o.matrix_world @ Vector(c) for o in scene.objects for c in o.bound_box]
    lo = Vector(min(c[i] for c in corners) for i in range(3))
    hi = Vector(max(c[i] for c in corners) for i in range(3))
    aim, size = (lo + hi) / 2, (hi - lo).length
    wall = view.get("wall")

    ground = material("ground", (0.78, 0.76, 0.72), 0.85)
    bpy.ops.mesh.primitive_plane_add(size=size * 60, location=(0, 0, lo.z) if not wall else (0, hi.y, 0), rotation=(math.pi / 2 if wall else 0, 0, 0))
    bpy.context.object.data.materials.append(ground)

    def light(at, wide, power, color):
        lamp = bpy.data.lights.new("lamp", "AREA")
        lamp.size, lamp.energy, lamp.color = wide * size, power * size * size, color
        o = bpy.data.objects.new("lamp", lamp)
        o.location = aim + Vector(at) * size
        o.rotation_euler = (aim - o.location).to_track_quat("-Z", "Y").to_euler()
        scene.collection.objects.link(o)

    k = view["light"]
    if wall:  # from the upper left and close to the wall, so the cuts read
        light((-2.0, -1.0, 1.7), 0.5, 95 * k, (1, 0.93, 0.84))
        light((1.8, -2.4, 0.2), 2.0, 22 * k, (0.87, 0.93, 1))
    else:
        light((-1.9, 1.3, 1.5), 0.6, 95 * k, (1, 0.93, 0.84))
        light((1.7, -2.0, 1.6), 2.0, 28 * k, (0.87, 0.93, 1))
    world = bpy.data.worlds.new("world")
    world.use_nodes = True
    sky = world.node_tree.nodes["Background"].inputs
    sky[0].default_value, sky[1].default_value = (0.86, 0.89, 0.93, 1), 0.42
    scene.world = world

    scene.render.resolution_x, scene.render.resolution_y = a.width, round(a.width * 420 / 765)
    lens = bpy.data.cameras.new("camera")
    lens.lens, lens.clip_end = 85, size * 100
    eye = bpy.data.objects.new("camera", lens)
    scene.collection.objects.link(eye)
    scene.camera = eye
    way = Vector(view["eye"]).normalized()
    eye.rotation_euler = (-way).to_track_quat("-Z", "Y").to_euler()
    near, far = size, size * 12
    for _ in range(24):  # as close as shows all of it
        d = (near + far) / 2
        eye.location = aim + way * d
        bpy.context.view_layer.update()
        seen = [world_to_camera_view(scene, eye, c) for c in corners]
        u, v = [s.x for s in seen], [s.y for s in seen]
        lens.shift_x += (max(u) + min(u) - 1) / 2
        lens.shift_y += (max(v) + min(v) - 1) / 2 * 420 / 765
        fits = max(u) - min(u) < 0.9 and max(v) - min(v) < 0.88
        near, far = (near, d) if fits else (d, far)

    scene.render.engine = "CYCLES"
    scene.cycles.device, scene.cycles.samples, scene.cycles.use_denoising = "CPU", a.samples, True
    scene.view_settings.view_transform = "AgX"
    scene.view_settings.look = "AgX - Medium High Contrast"
    scene.render.image_settings.file_format, scene.render.image_settings.quality = "JPEG", 88
    scene.render.filepath = os.path.join(os.path.abspath(a.out), f"{name}.jpg")
    bpy.ops.render.render(write_still=True)
    print(scene.render.filepath, flush=True)


for name in a.ids or CARDS:
    picture(name)
