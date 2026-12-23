#!/usr/bin/env python3
"""A picture of a gallery project as the finished piece: inlays filled, brass pins in, the waste gone (Blender's Cycles, on the CPU).
The surface is the simulated cut, not a drawing: made with `cargo run --release --example heightmap`. It is still a render,
so say that where it is shown.
  pip install bpy numpy            # Blender as a module; the wheel must match your Python
  cargo run --release --example heightmap -- star.patio star.hm 9
  scripts/gallery-render.py star.patio star.hm out.jpg [--view whole|close] [--samples 96] [--width 1600]
The project must be cut out by an outside profile of one round shape. Drill operations with a flat cutter are taken as pins.
"""
import argparse, json, math
import bpy, numpy as np
from mathutils import Vector

ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
ap.add_argument("project"); ap.add_argument("heights"); ap.add_argument("out")
ap.add_argument("--view", default="whole", choices=["whole", "close"])
ap.add_argument("--samples", type=int, default=96)
ap.add_argument("--width", type=int, default=1600)
a = ap.parse_args()

data = json.load(open(a.project, encoding="utf-8"))["data"]
with open(a.heights, "rb") as f:
    head = json.loads(f.readline())
    z = np.frombuffer(f.read(), "<f4").reshape(head["ny"], head["nx"]).copy()
cell, ny, nx, t = head["cell"], head["ny"], head["nx"], head["t"]
ops, tools = {o["id"]: o["p"] for o in data["ops"]}, {x["id"]: x for x in data["tools"]}
shape = lambda l: np.array(l["pts"], float).reshape(-1, 2) / 1000
of = lambda kind: [(l, ops[l["op"]]) for l in data["loops"] if l.get("op") and ops[l["op"]]["type"] == kind]
xs, ys = head["ox"] + np.arange(nx) * cell, head["oy"] + np.arange(ny) * cell
X, Y = np.meshgrid(xs, ys)

rim = shape(of("outside")[0][0])
c = (rim.min(0) + rim.max(0)) / 2
R = (rim.max(0) - rim.min(0)).max() / 2

wood = np.zeros_like(z)  # 0 the board, 1 light inlay, 2 pale filler in the dimples
for l, _ in of("inlay"):
    p = shape(l)
    lo, hi = ((p.min(0) - [head["ox"], head["oy"]]) / cell).astype(int) - 2, ((p.max(0) - [head["ox"], head["oy"]]) / cell).astype(int) + 3
    s = np.s_[lo[1]:hi[1], lo[0]:hi[0]]
    inside = np.zeros_like(z[s], bool)
    for (x1, y1), (x2, y2) in zip(p, np.roll(p, -1, 0)):
        if y1 != y2:
            inside ^= ((y1 > Y[s]) != (y2 > Y[s])) & (X[s] < (x2 - x1) * (Y[s] - y1) / (y2 - y1) + x1)
    z[s][inside], wood[s][inside] = 0, 1
pins = []
for l, p in of("drill"):
    x, y = shape(l).mean(0)
    tool = tools[p["tool"]]
    if tool["shape"] == "flat":
        pins.append((x, y, tool["dia"] / 2))
        continue
    r = p["depth"] * math.tan(math.radians(tool["angle"] / 2)) + cell / 2
    i, j, n = int((x - head["ox"]) / cell), int((y - head["oy"]) / cell), int(r / cell) + 2
    s = np.s_[max(0, j - n):j + n + 1, max(0, i - n):i + n + 1]
    dot = np.hypot(X[s] - x, Y[s] - y) < r
    z[s][dot], wood[s][dot] = np.maximum(z[s][dot], -0.25), 2

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
link = scene.collection.objects.link


def material(name, rough, metal=0.0):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    b = m.node_tree.nodes["Principled BSDF"]
    b.inputs["Roughness"].default_value, b.inputs["Metallic"].default_value = rough, metal
    return m, m.node_tree.nodes, m.node_tree.links, b


def grain(nodes, links, dark, light, scale):
    """Long streaks along X, from noise stretched along the board."""
    geo, mp = nodes.new("ShaderNodeNewGeometry"), nodes.new("ShaderNodeMapping")
    mp.inputs["Scale"].default_value = (0.006 * scale, 0.11 * scale, 0.05)
    noise, ramp = nodes.new("ShaderNodeTexNoise"), nodes.new("ShaderNodeValToRGB")
    noise.inputs["Scale"].default_value, noise.inputs["Detail"].default_value, noise.inputs["Distortion"].default_value = 1.0, 9, 0.7
    ramp.color_ramp.elements[0].position, ramp.color_ramp.elements[1].position = 0.3, 0.72
    ramp.color_ramp.elements[0].color, ramp.color_ramp.elements[1].color = (*dark, 1), (*light, 1)
    links.new(geo.outputs["Position"], mp.inputs["Vector"]); links.new(mp.outputs["Vector"], noise.inputs["Vector"])
    links.new(noise.outputs["Fac"], ramp.inputs["Fac"])
    return ramp.outputs["Color"]


walnut, N, L, bsdf = material("walnut", 0.5)
bsdf.inputs["Specular IOR Level"].default_value = 0.25  # oiled, not varnished
dark = grain(N, L, (0.045, 0.018, 0.009), (0.13, 0.057, 0.027), 1)
maple = grain(N, L, (0.55, 0.36, 0.18), (0.72, 0.52, 0.29), 1.5)
kind, one, two = N.new("ShaderNodeAttribute"), N.new("ShaderNodeMix"), N.new("ShaderNodeMix")
kind.attribute_name = "wood"
for m in (one, two):
    m.data_type = "RGBA"
is_one, is_two = N.new("ShaderNodeMath"), N.new("ShaderNodeMath")
is_one.operation, is_two.operation = "GREATER_THAN", "GREATER_THAN"
is_one.inputs[1].default_value, is_two.inputs[1].default_value = 0.5, 1.5
L.new(kind.outputs["Fac"], is_one.inputs[0]); L.new(kind.outputs["Fac"], is_two.inputs[0])
L.new(is_one.outputs[0], one.inputs["Factor"]); L.new(dark, one.inputs[6]); L.new(maple, one.inputs[7])
L.new(is_two.outputs[0], two.inputs["Factor"]); L.new(one.outputs[2], two.inputs[6]); two.inputs[7].default_value = (0.8, 0.7, 0.52, 1)
L.new(two.outputs[2], bsdf.inputs["Base Color"])

keep = np.hypot(X - c[0], Y - c[1]) < R - 0.6
mesh = bpy.data.meshes.new("top")
index = np.where(keep, np.cumsum(keep).reshape(keep.shape) - 1, -1)
quads = np.stack([index[:-1, :-1], index[:-1, 1:], index[1:, 1:], index[1:, :-1]], -1).reshape(-1, 4)
quads = quads[(quads >= 0).all(1)]
mesh.vertices.add(int(keep.sum()))
mesh.vertices.foreach_set("co", np.stack([X[keep], Y[keep], z[keep]], -1).astype("f4").ravel())
mesh.loops.add(quads.size); mesh.loops.foreach_set("vertex_index", quads.ravel().astype("i4"))
mesh.polygons.add(len(quads))
mesh.polygons.foreach_set("loop_start", np.arange(0, quads.size, 4, dtype="i4"))
mesh.attributes.new("wood", "FLOAT", "POINT").data.foreach_set("value", wood[keep].astype("f4"))
mesh.update(calc_edges=True)
mesh.materials.append(walnut)
link(bpy.data.objects.new("top", mesh))

# the side: a turned profile with the sharp edge just broken
prof, seg = [(R - 1.0, 0), (R - 0.45, -0.1), (R - 0.12, -0.45), (R, -1), (R, -t + 0.6), (R - 0.6, -t), (0.01, -t)], 512
ang = np.linspace(0, 2 * np.pi, seg, endpoint=False)
verts = [(c[0] + r * math.cos(q), c[1] + r * math.sin(q), h) for r, h in prof for q in ang]
faces = [(i * seg + k, (i + 1) * seg + k, (i + 1) * seg + (k + 1) % seg, i * seg + (k + 1) % seg) for i in range(len(prof) - 1) for k in range(seg)]
side = bpy.data.meshes.new("side")
side.from_pydata(verts, [], faces)
side.polygons.foreach_set("use_smooth", [True] * len(faces))
side.materials.append(walnut)
link(bpy.data.objects.new("side", side))

brass, *_, b = material("brass", 0.38, 1.0)
b.inputs["Base Color"].default_value = (0.9, 0.52, 0.13, 1)
for x, y, r in pins:
    bpy.ops.mesh.primitive_cylinder_add(vertices=64, radius=r, depth=2, location=(x, y, -0.97))
    bpy.context.object.data.materials.append(brass)

table, N, L, b = material("table", 0.6)
b.inputs["Base Color"].default_value = (0.62, 0.6, 0.56, 1)
bpy.ops.mesh.primitive_plane_add(size=8000, location=(c[0], c[1], -t - 0.05))
bpy.context.object.data.materials.append(table)


def light(x, y, h, size, power, colour):
    lamp = bpy.data.lights.new("lamp", "AREA")
    lamp.size, lamp.energy, lamp.color = size, power, colour
    o = bpy.data.objects.new("lamp", lamp)
    o.location = (c[0] + x, c[1] + y, h)
    o.rotation_euler = (Vector((c[0], c[1], 0)) - o.location).to_track_quat("-Z", "Y").to_euler()
    link(o)


# low light from the upper left, so the cuts read; a soft fill from the other side
light(-R * 2.6, R * 2.2, R * 1.7, R * 0.9, 190 * R * R, (1, 0.93, 0.84))
light(-R * 0.2, R * 3.4, R * 3.6, R * 2.2, 38 * R * R, (1, 0.96, 0.9))  # seen in the brass
light(R * 2.4, -R * 1.2, R * 2.6, R * 2.4, 34 * R * R, (0.86, 0.92, 1))
world = bpy.data.worlds.new("world")
world.use_nodes = True
world.node_tree.nodes["Background"].inputs[0].default_value = (0.75, 0.78, 0.82, 1)
world.node_tree.nodes["Background"].inputs[1].default_value = 0.28
scene.world = world

cam = bpy.data.cameras.new("cam")
eye = bpy.data.objects.new("cam", cam)
if a.view == "whole":
    aim, frm, cam.lens = Vector((c[0], c[1] - R * 0.05, -t / 2)), Vector((c[0] - R * 0.25, c[1] - R * 2.3, R * 4.9)), 78
else:
    inlays = of("inlay")
    q = shape(inlays[0][0]).mean(0) if inlays else c
    aim, frm, cam.lens = Vector((q[0] - R * 0.24, q[1] - R * 0.06, 0)), Vector((q[0] - R * 0.5, q[1] - R * 1.3, R * 0.95)), 70
    cam.dof.use_dof, cam.dof.focus_distance, cam.dof.aperture_fstop = True, (aim - frm).length, 0.02
cam.clip_end = 1e5
eye.location, eye.rotation_euler = frm, (aim - frm).to_track_quat("-Z", "Y").to_euler()
link(eye)
scene.camera = eye
scene.render.engine = "CYCLES"
scene.cycles.device, scene.cycles.samples, scene.cycles.use_denoising = "CPU", a.samples, True
scene.view_settings.view_transform = "AgX"
scene.view_settings.look = "AgX - Medium High Contrast"
scene.render.resolution_x, scene.render.resolution_y = a.width, round(a.width * (0.8 if a.view == "whole" else 0.62))
scene.render.image_settings.file_format, scene.render.image_settings.quality = "JPEG", 88
scene.render.filepath = a.out
bpy.ops.render.render(write_still=True)
