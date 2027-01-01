"""Models and renders DeckFlux's own mascots into app/src-tauri/mascots.

    blender --background --factory-startup --python scripts/mascots.py [-- name ...]

Every mascot is built from primitives here, so there is no asset with another
license in the repository. Each state has two frames, 128 x 128, transparent.
"""

import math
import pathlib
import sys

import bpy
from mathutils import Vector

OUT = pathlib.Path(__file__).resolve().parent.parent / "app" / "src-tauri" / "mascots"
SIZE = 128
STATES = ("nodata", "idle", "working", "waiting", "done")


def colour(code):
    def linear(c):
        return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4

    return tuple(linear(int(code[i : i + 2], 16) / 255) for i in (0, 2, 4)) + (1.0,)


def material(code, glow=0.0):
    name = f"{code}-{glow}"
    found = bpy.data.materials.get(name)
    if found:
        return found
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    shader = mat.node_tree.nodes["Principled BSDF"]
    shader.inputs["Base Color"].default_value = colour(code)
    shader.inputs["Roughness"].default_value = 0.55
    if glow:
        shader.inputs["Emission Color"].default_value = colour(code)
        shader.inputs["Emission Strength"].default_value = glow
    return mat


def finish(obj, code, glow=0.0, smooth=True):
    obj.data.materials.append(material(code, glow))
    if smooth:
        for face in obj.data.polygons:
            face.use_smooth = True
    return obj


# The camera looks along +Y: x is right, z is up, a smaller y is nearer.
def ball(at, size, code, glow=0.0, turn=(0, 0, 0)):
    bpy.ops.mesh.primitive_uv_sphere_add(segments=32, ring_count=16, location=at, rotation=turn)
    obj = bpy.context.object
    obj.scale = size if isinstance(size, tuple) else (size,) * 3
    return finish(obj, code, glow)


def box(at, size, code, round_=0.15, turn=(0, 0, 0), glow=0.0):
    bpy.ops.mesh.primitive_cube_add(size=2, location=at, rotation=turn)
    obj = bpy.context.object
    obj.scale = size
    bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)
    if round_:
        bevel = obj.modifiers.new("bevel", "BEVEL")
        bevel.width = round_
        bevel.segments = 6
    return finish(obj, code, glow, smooth=bool(round_))


def cone(at, radius, height, code, turn=(0, 0, 0), flat=1.0):
    bpy.ops.mesh.primitive_cone_add(
        vertices=32, radius1=radius, radius2=radius * 0.12, depth=height, location=at, rotation=turn
    )
    obj = bpy.context.object
    obj.scale = (1, flat, 1)
    bevel = obj.modifiers.new("bevel", "BEVEL")
    bevel.width = radius * 0.12
    bevel.segments = 4
    return finish(obj, code)


def stroke(points, code, width=0.05, glow=0.0):
    curve = bpy.data.curves.new("line", "CURVE")
    curve.dimensions = "3D"
    curve.bevel_depth = width
    curve.use_fill_caps = True
    spline = curve.splines.new("BEZIER")
    spline.bezier_points.add(len(points) - 1)
    for point, at in zip(spline.bezier_points, points):
        point.co = Vector(at)
        point.handle_left_type = point.handle_right_type = "AUTO"
    obj = bpy.data.objects.new("line", curve)
    bpy.context.collection.objects.link(obj)
    obj.data.materials.append(material(code, glow))
    for at in (points[0], points[-1]):
        ball(at, width, code, glow)
    return obj


def face(state, frame, z, y, spread, ink="1d1414", glow=0.0, mouth=True, size=1.0, low=0.34):
    """Eyes and mouth of a state, on a surface whose front is at depth y."""
    r = 0.13 * size
    blink = state == "idle" and frame == 1
    for side in (-1, 1):
        x = side * spread
        if state == "nodata" or blink:
            stroke([(x - r, y, z), (x, y, z - r * 0.5), (x + r, y, z)], ink, 0.035 * size, glow)
        elif state == "done":
            stroke([(x - r, y, z - 0.04), (x, y, z + r * 0.8), (x + r, y, z - 0.04)], ink, 0.042 * size, glow)
        else:
            big = 1.35 if state == "waiting" else 1.0
            tall = 0.72 if state == "working" else 1.0
            ball((x, y, z), (r * big, 0.06, r * big * tall), ink, glow)
            if not glow:
                ball((x + r * 0.35, y - 0.06, z + r * 0.4 * tall), r * 0.32 * big, "ffffff", 0.9)
    if not mouth:
        return
    m = z - low
    if state == "waiting":
        ball((0, y - 0.04, m - 0.02), (0.08, 0.05, 0.11), ink, glow)
    elif state == "done":
        ball((0, y - 0.03, m), (0.15, 0.05, 0.1), "7a2f3a", glow)
        ball((0, y - 0.07, m - 0.035), (0.08, 0.03, 0.045), "ff8fa0", glow)
    elif state == "working":
        stroke([(-0.08, y - 0.05, m), (0.08, y - 0.05, m)], ink, 0.028, glow)
    elif state == "idle":
        stroke([(-0.11, y - 0.04, m + 0.03), (0, y - 0.06, m - 0.04), (0.11, y - 0.04, m + 0.03)], ink, 0.028, glow)
    else:
        ball((0, y - 0.04, m), 0.04, ink, glow)


def blush(z, y, spread):
    for side in (-1, 1):
        ball((side * spread, y, z), (0.15, 0.03, 0.08), "ff8f8f")


def paws(state, frame, code, z=-1.15, spread=0.55, y=-0.75):
    """Two front paws; while working they type on a little laptop."""
    if state != "working":
        for side in (-1, 1):
            ball((side * spread, y, z), (0.24, 0.24, 0.18), code)
        return
    box((0, -1.55, z - 0.2), (0.66, 0.34, 0.05), "9aa3b5", 0.03)
    box((0, -1.88, z + 0.05), (0.66, 0.04, 0.3), "c3cad8", 0.05, turn=(math.radians(-8), 0, 0))
    ball((0, -1.93, z + 0.07), (0.09, 0.02, 0.09), "7dd3fc", 2.0)
    for side in (-1, 1):
        up = 0.2 if (side > 0) == (frame == 0) else 0.0
        ball((side * (spread + 0.3), -1.5, z - 0.02 + up), (0.21, 0.21, 0.16), code)


def body(code, z=-0.85, wide=0.72, belly=None):
    ball((0, 0.05, z), (wide, 0.6, 0.62), code)
    if belly:
        ball((0, -0.36, z - 0.05), (wide * 0.62, 0.3, 0.44), belly)


def cat(state, frame, fur, belly, ear_in, stripes=None, eyes="1d1414", fat=False):
    body(fur, belly=belly, wide=1.18 if fat else 0.72)
    head = (1.18, 0.86, 0.94)
    ball((0, 0, 0.22), head, fur)
    for side in (-1, 1):
        cone((side * 0.72, 0.02, 1.08), 0.42, 0.72, fur, turn=(0, side * 0.42, 0), flat=0.5)
        cone((side * 0.72, -0.2, 1.04), 0.23, 0.46, ear_in, turn=(0, side * 0.42, 0), flat=0.3)
    ball((0, -0.68, -0.1), (0.46, 0.25, 0.28), belly)
    ball((0, -0.94, 0.02), (0.08, 0.05, 0.055), "e8727f")
    if stripes:
        for x, lean in ((-0.26, -0.12), (0, 0), (0.26, 0.12)):
            stroke([(x + lean, -0.52, 0.99), (x, -0.76, 0.72)], stripes, 0.055)
    for side in (-1, 1):
        for dz in (0.03, -0.12):
            stroke([(side * 0.62, -0.86, -0.08 + dz), (side * 1.3, -0.6, -0.04 + dz * 1.8)], "e9e4dc", 0.014)
    face(state, frame, 0.28, -0.88, 0.45, eyes, low=0.44)
    blush(0.02, -0.76, 0.76)
    tail = 0.18 if frame else 0.0
    stroke([(0.5, 0.3, -1.1), (1.28, 0.2, -0.95), (1.42 - tail, 0.15, -0.3 + tail)], fur, 0.15)
    paws(state, frame, belly, spread=0.72 if fat else 0.42)


def hacker_cat(state, frame):
    cat(state, frame, "4a4f5c", "dcdfe6", "ef9aa6")
    # A hood round the head and green glasses.
    ring = []
    for i in range(0, 13):
        a = math.radians(-35 + i * 250 / 12)
        ring.append((math.cos(a) * 1.22, -0.35, 0.24 + math.sin(a) * 0.98))
    stroke(ring, "1f7a4d", 0.17)
    ball((0, 0.42, 0.26), (1.3, 0.72, 1.1), "186340")
    for side in (-1, 1):
        frame_ = [(side * 0.45 + math.cos(t / 12 * math.tau) * 0.25, -0.98, 0.28 + math.sin(t / 12 * math.tau) * 0.22) for t in range(13)]
        stroke(frame_, "34f59b", 0.032, glow=2.5)
    stroke([(-0.2, -0.98, 0.3), (0.2, -0.98, 0.3)], "34f59b", 0.025, glow=2.5)


def dog(state, frame, fur, belly, ears, floppy):
    body(fur, belly=belly)
    ball((0, 0, 0.22), (1.12, 0.88, 0.94), fur)
    for side in (-1, 1):
        if floppy:
            lift = 0.08 if frame and state in ("waiting", "done") else 0.0
            ball((side * 1.08, -0.08, 0.28 + lift), (0.3, 0.24, 0.68), ears, turn=(0, -side * 0.28, 0))
        else:
            cone((side * 0.68, 0.02, 1.08), 0.4, 0.66, ears, turn=(0, side * 0.38, 0), flat=0.5)
            cone((side * 0.68, -0.2, 1.03), 0.2, 0.4, belly, turn=(0, side * 0.38, 0), flat=0.3)
            ball((side * 0.44, -0.74, 0.66), (0.13, 0.08, 0.09), belly)
    ball((0, -0.7, -0.12), (0.52, 0.36, 0.36), belly)
    ball((0, -1.06, 0.05), (0.15, 0.09, 0.11), "241a18")
    face(state, frame, 0.34, -0.9, 0.42, low=0.62)
    if state in ("idle", "done") and not (state == "idle" and frame):
        ball((0.07, -1.02, -0.4), (0.1, 0.05, 0.13), "ff7f93")
    blush(0.02, -0.76, 0.76)
    wag = 0.35 if frame else 0.0
    stroke([(0.55, 0.3, -0.9), (1.15, 0.25, -0.65), (1.15 + wag * 0.6, 0.2, -0.15 + wag * 0.3)], fur, 0.14)
    paws(state, frame, belly, spread=0.42)


def capybara(state, frame):
    fur, snout, dark = "a9764a", "c69567", "5d3d26"
    body(fur, wide=0.98)
    box((0, 0, 0.18), (1.0, 0.72, 0.86), fur, 0.6)
    box((0, -0.68, -0.12), (0.66, 0.34, 0.44), snout, 0.3)
    for side in (-1, 1):
        ball((side * 0.74, 0.05, 1.05), (0.22, 0.14, 0.24), dark)
        ball((side * 0.22, -1.03, 0.1), (0.065, 0.03, 0.05), dark)
    face(state, frame, 0.5, -0.76, 0.6, size=0.8, mouth=False)
    open_ = 0.09 if state == "waiting" else 0.025
    ball((0, -1.03, -0.3), (0.14, 0.03, open_), dark)
    blush(0.14, -0.74, 0.8)
    # The yuzu it carries, which bounces along.
    up = 0.08 if frame and state != "nodata" else 0.0
    ball((0.1, -0.1, 1.28 + up), (0.34, 0.34, 0.3), "ffb21f")
    ball((0.24, -0.3, 1.55 + up), (0.16, 0.05, 0.08), "4d9b3f", turn=(0, -0.5, 0))
    paws(state, frame, dark, spread=0.46)


def panda(state, frame):
    body("f4f1ea", belly=None)
    ball((0, 0, 0.22), (1.14, 0.88, 0.96), "f4f1ea")
    for side in (-1, 1):
        ball((side * 0.86, 0.05, 0.98), (0.34, 0.2, 0.34), "33333c")
        ball((side * 0.46, -0.7, 0.28), (0.31, 0.16, 0.37), "33333c", turn=(0, side * 0.35, 0))
    ball((0, -0.9, -0.02), (0.11, 0.06, 0.075), "33333c")
    face(state, frame, 0.3, -0.9, 0.45, "ffffff" if state in ("nodata", "done") or (state == "idle" and frame) else "0d0d12", low=0.52)
    blush(-0.08, -0.76, 0.78)
    paws(state, frame, "33333c", spread=0.5)


def frog(state, frame):
    skin, pale = "63b84a", "e4f2a8"
    body(skin, belly=pale)
    ball((0, 0, 0.05), (1.2, 0.86, 0.82), skin)
    for side in (-1, 1):
        ball((side * 0.6, -0.1, 0.82), (0.46, 0.42, 0.44), skin)
        ball((side * 0.6, -0.42, 0.84), (0.31, 0.16, 0.31), "ffffff")
    face(state, frame, 0.84, -0.6, 0.6, mouth=False)
    m = -0.06
    if state == "waiting":
        ball((0, -0.86, m - 0.08), (0.2, 0.06, 0.2), "7a2f3a")
    else:
        dip = {"done": 0.28, "idle": 0.18, "nodata": 0.08, "working": 0.02}[state]
        stroke([(-0.52, -0.8, m + 0.05), (0, -0.9, m - dip), (0.52, -0.8, m + 0.05)], "234a1c", 0.035)
    blush(0.08, -0.74, 0.82)
    paws(state, frame, skin, spread=0.55)


def penguin(state, frame):
    ink, white = "33415c", "f7f7f2"
    ball((0, 0.05, 0.0), (1.05, 0.82, 1.32), ink)
    ball((0, -0.4, -0.22), (0.78, 0.5, 0.95), white)
    for side in (-1, 1):
        ball((side * 0.3, -0.62, 0.42), (0.42, 0.24, 0.44), white)
        flap = 0.55 if state in ("waiting", "done") and frame else 0.18
        ball((side * 1.04, -0.05, -0.15), (0.17, 0.3, 0.6), ink, turn=(0, -side * flap, 0))
        ball((side * 0.4, -0.5, -1.28), (0.3, 0.36, 0.13), "ffa62b")
    face(state, frame, 0.48, -0.88, 0.34, mouth=False)
    gape = 0.09 if state in ("waiting", "done") else 0.0
    cone((0, -1.02, 0.14 + gape * 0.5), 0.2, 0.34, "ffa62b", turn=(math.radians(100), 0, 0), flat=0.55)
    if gape:
        cone((0, -0.98, 0.0), 0.14, 0.24, "e8891a", turn=(math.radians(112), 0, 0), flat=0.5)
    blush(0.18, -0.86, 0.6)
    paws(state, frame, ink, spread=0.8) if state == "working" else None


def axolotl(state, frame):
    skin, frill = "ffb3c7", "f0608f"
    body(skin, belly="ffd9e3")
    ball((0, 0, 0.18), (1.1, 0.8, 0.8), skin)
    sway = 0.12 if frame else 0.0
    for side in (-1, 1):
        for i, (dx, dz) in enumerate(((1.45, 0.85), (1.62, 0.3), (1.45, -0.22))):
            tip = (side * dx, 0.15, dz + (sway if i != 1 else -sway))
            stroke([(side * 0.8, 0.2, 0.2 + (dz - 0.3) * 0.4), tip], frill, 0.1)
            ball(tip, 0.15, frill)
    face(state, frame, 0.3, -0.8, 0.55, size=0.85, low=0.34)
    blush(0.02, -0.72, 0.76)
    paws(state, frame, skin, spread=0.45)


def blob(state, frame, skin, shape="round"):
    squash = 0.08 if frame and state != "nodata" else 0.0
    if state == "nodata":
        squash = 0.14 if frame else 0.08
    ball((0, 0, -0.2 - squash), (1.12 + squash, 0.9, 1.08 - squash), skin)
    if shape == "cloud":
        for x, z, r in ((-0.72, 0.45, 0.55), (0, 0.72, 0.64), (0.72, 0.45, 0.55)):
            ball((x, 0.15, z - squash), (r, r * 0.8, r), skin)
    else:
        cone((0.1, 0.1, 0.92 - squash), 0.34, 0.55, skin, turn=(0, 0.35, 0))
    face(state, frame, 0.02 - squash, -0.94, 0.42, low=0.42)
    blush(-0.28 - squash, -0.82, 0.7)
    paws(state, frame, skin, spread=0.95, y=-0.35) if state == "working" else None


def ghost(state, frame):
    skin = "eef0ff"
    up = 0.14 if frame else 0.0
    ball((0, 0, 0.3 + up), (1.05, 0.8, 1.0), skin)
    box((0, 0, -0.35 + up), (1.04, 0.66, 0.62), skin, 0.25)
    for i, x in enumerate((-0.72, -0.24, 0.24, 0.72)):
        drop = 0.14 if (i + frame) % 2 else 0.0
        ball((x, 0, -0.95 + up - drop), (0.28, 0.5, 0.3), skin)
    face(state, frame, 0.34 + up, -0.84, 0.38, "2a2550", low=0.42)
    blush(0.04 + up, -0.76, 0.66)
    for side in (-1, 1):
        lift = 0.5 if state in ("waiting", "done") and frame else 0.0
        ball((side * 1.14, -0.2, -0.15 + up + lift), (0.24, 0.2, 0.19), skin)
    if state == "working":
        paws(state, frame, skin)


def terminal(state, frame):
    """A square-headed helper whose face is a terminal screen."""
    case, dark = "e8e3d6", "121a16"
    body("c9c2b0", wide=0.62)
    box((0, 0, 0.25), (1.2, 0.62, 0.95), case, 0.24)
    box((0, -0.62, 0.27), (0.96, 0.05, 0.72), dark, 0.1)
    green, y = "4dff9a", -0.7
    if state == "idle":
        stroke([(-0.55, y, 0.52), (-0.28, y, 0.32), (-0.55, y, 0.12)], green, 0.055, 2.5)
        if not frame:
            stroke([(0.0, y, 0.12), (0.45, y, 0.12)], green, 0.055, 2.5)
    elif state == "working":
        for i, (w, z) in enumerate(((1.1, 0.62), (0.7, 0.38), (0.95, 0.14), (0.5, -0.1))):
            length = w if (i + frame) % 2 else w * 0.6
            stroke([(-0.6, y, z), (-0.6 + length, y, z)], green, 0.045, 2.5)
    else:
        ink = {"waiting": "ffc02e", "done": green, "nodata": "5b7c6b"}[state]
        face(state, frame, 0.36, y, 0.4, ink, 2.2, low=0.4)
    ball((0.85, -0.66, -0.55), 0.06, "ff6b6b" if state == "waiting" and frame else "7a8a82", 1.0)
    stroke([(0, 0, 1.15), (0, 0, 1.45)], "8d877a", 0.05)
    ball((0, 0, 1.52), 0.13, "ffc02e" if state == "waiting" else green, 1.8)
    paws(state, frame, "c9c2b0", spread=0.5)


def voxel(state, frame):
    """A little pixel slime with a sprout, DeckFlux's own pixel pet."""
    rows = (
        "......ll...",
        "....ll.....",
        ".....l.....",
        "...#####...",
        "..#######..",
        ".#########.",
        "###########",
        "###########",
        ".#########.",
    )
    u, skin = 0.24, "8b6cf0"
    up = u * 0.5 if frame and state != "nodata" else 0.0
    for r, row in enumerate(rows):
        for c, cell in enumerate(row):
            if cell != ".":
                z = 1.15 - r * u + up
                box(((c - 5) * u, 0, z), (u / 2, 0.36, u / 2), "59c46b" if cell == "l" else skin, 0.015)
    y, z = -0.4, 1.15 - 5.5 * u + up
    ink = "14102e"
    for side in (-1, 1):
        x = side * 2 * u
        if state == "nodata" or (state == "idle" and frame):
            box((x, y, z - u / 4), (u * 0.75, 0.05, u / 6), ink, 0)
        elif state == "done":
            for dx, dz in ((-0.6, 0), (0, 0.55), (0.6, 0)):
                box((x + dx * u, y, z + dz * u), (u * 0.32, 0.05, u * 0.32), ink, 0)
        else:
            h = {"working": 0.35, "waiting": 0.75}.get(state, 0.55)
            box((x, y, z), (u * 0.5, 0.05, u * h), ink, 0)
            box((x + u * 0.18, y - 0.06, z + u * h * 0.45), (u * 0.14, 0.02, u * 0.14), "ffffff", 0, glow=1.0)
    if state == "waiting":
        box((0, y, z - 1.7 * u), (u * 0.5, 0.05, u * 0.6), ink, 0)
    elif state == "done":
        box((0, y, z - 1.6 * u), (u * 1.1, 0.05, u * 0.4), ink, 0)
    else:
        box((0, y, z - 1.5 * u), (u * 0.6, 0.05, u * 0.17), ink, 0)
    if state == "working":
        paws(state, frame, skin, spread=0.6)


def fox(state, frame):
    cat_like = "f08040"
    body(cat_like, belly="fff1e0")
    ball((0, 0, 0.2), (1.12, 0.84, 0.88), cat_like)
    for side in (-1, 1):
        cone((side * 0.72, 0.02, 1.16), 0.48, 0.95, cat_like, turn=(0, side * 0.45, 0), flat=0.45)
        cone((side * 0.72, -0.2, 1.1), 0.24, 0.6, "5b2b1e", turn=(0, side * 0.45, 0), flat=0.3)
        ball((side * 0.62, -0.5, -0.14), (0.48, 0.34, 0.33), "fff1e0", turn=(0, side * 0.35, 0))
    ball((0, -0.72, -0.18), (0.36, 0.34, 0.25), "fff1e0")
    ball((0, -1.05, -0.06), (0.11, 0.07, 0.08), "33201a")
    face(state, frame, 0.32, -0.86, 0.45, low=0.54)
    blush(0.0, -0.84, 0.74)
    tail = 0.2 if frame else 0.0
    stroke([(0.55, 0.35, -1.1), (1.35, 0.3, -0.85), (1.45 - tail, 0.25, -0.2 + tail)], cat_like, 0.25)
    ball((1.45 - tail, 0.25, -0.15 + tail), 0.28, "fff1e0")
    paws(state, frame, "5b2b1e", spread=0.4)


def robot(state, frame):
    shell, side_ = "a7f3e0", "2dbfa6"
    body(side_, wide=0.62)
    box((0, 0, 0.22), (1.12, 0.7, 0.98), shell, 0.62)
    box((0, -0.66, 0.2), (0.84, 0.08, 0.64), "123238", 0.32)
    for side in (-1, 1):
        box((side * 1.22, 0, 0.18), (0.16, 0.3, 0.36), side_, 0.14)
    face(state, frame, 0.32, -0.76, 0.38, "7ff7de", 1.8, low=0.38)
    stroke([(0, 0, 1.15), (0, 0, 1.46)], "9fb8b4", 0.06)
    lamp = {"working": "7dd3fc", "waiting": "fbbf24"}.get(state, "5eead4")
    ball((0, 0, 1.54), 0.17, lamp, 2.0 if frame else 0.5)
    paws(state, frame, side_, spread=0.46)


def jelly(state, frame):
    skin = "b3bdff"
    up = 0.14 if frame else 0.0
    ball((0, 0, 0.42 + up), (1.08, 0.82, 0.92), skin)
    ball((0, -0.05, 0.02 + up), (1.16, 0.86, 0.34), skin)
    for i, x in enumerate((-0.66, -0.22, 0.22, 0.66)):
        bend = 0.18 if (i + frame) % 2 else -0.18
        stroke([(x, 0, -0.1 + up), (x + bend, 0, -0.6 + up), (x, 0, -0.98 + up), (x + bend, 0, -1.3 + up)], "8b9cf7", 0.11)
    face(state, frame, 0.44 + up, -0.84, 0.4, "27235c", low=0.34)
    blush(0.18 + up, -0.76, 0.68)
    if state == "working":
        paws(state, frame, skin)


def pixels(rows, u, top, skin, depth=0.36):
    for r, row in enumerate(rows):
        for c, cell in enumerate(row):
            if cell != ".":
                x = (c - (len(row) - 1) / 2) * u
                box((x, 0, top - r * u), (u / 2, depth, u / 2), skin, 0.015)


def pixel_crab(state, frame):
    """A terracotta pixel crab, DeckFlux's mascot for Claude Code."""
    skin, dark = "e0734f", "2b140d"
    u = 0.23
    up = {"waiting": 1, "done": 1}.get(state, 0)
    # Claws: raised when it wants you or has finished, snapping while it works.
    for side in (-1, 1):
        snap = state == "working" and (side > 0) == (frame == 0)
        lift = u * (2 if up else 0) + (u if up and frame else 0)
        claw = ("#.#", "###", ".#.") if not snap else (".#.", "###", ".#.")
        for r, row in enumerate(claw):
            for c, cell in enumerate(row):
                if cell != ".":
                    x = side * (4.6 * u + (c - 1) * u)
                    box((x, -0.1, 0.35 - r * u + lift), (u / 2, 0.3, u / 2), skin, 0.015)
        box((side * 3.9 * u, 0, -0.3 + lift / 2), (u / 2, 0.24, u * (0.6 + lift)), "c85c3a", 0.015)
    pixels(("..#####..", ".#######.", "#########", "#########", "#########", ".#######."), u, 0.55, skin)
    for c, x in enumerate((-3.4, -1.6, 1.6, 3.4)):
        step = u * 0.4 if state == "working" and (c + frame) % 2 else 0.0
        box((x * u, 0, -0.98 + step), (u / 2, 0.3, u * 0.8), "c85c3a", 0.015)
    y, z = -0.4, 0.55 - 1.7 * u
    for side in (-1, 1):
        x = side * 1.7 * u
        if state == "nodata" or (state == "idle" and frame):
            box((x, y, z - u / 4), (u * 0.62, 0.05, u / 6), dark, 0)
        elif state == "done":
            for dx, dz in ((-0.55, 0), (0, 0.5), (0.55, 0)):
                box((x + dx * u, y, z + dz * u), (u * 0.3, 0.05, u * 0.3), dark, 0)
        else:
            h = {"working": 0.35, "waiting": 0.8}.get(state, 0.6)
            box((x, y, z), (u * 0.45, 0.05, u * h), dark, 0)
            box((x + u * 0.16, y - 0.06, z + u * h * 0.45), (u * 0.13, 0.02, u * 0.13), "ffffff", 0, glow=1.0)
    mouth = {"waiting": (0.45, 0.5), "done": (1.0, 0.4)}.get(state, (0.6, 0.15))
    box((0, y, z - 1.6 * u), (u * mouth[0], 0.05, u * mouth[1]), dark, 0)
    blush(z - 1.2 * u, -0.38, 3.1 * u)


def code_cloud(state, frame):
    """A blue cloud with a little screen, DeckFlux's mascot for Codex."""
    skin, deep = "5b8cff", "3f6fe8"
    ball((0, 0.1, 0.1), (1.16, 0.78, 0.98), skin)
    for i, (x, z, r) in enumerate(((-0.92, 0.45, 0.5), (-0.42, 0.98, 0.54), (0.42, 0.98, 0.54), (0.92, 0.45, 0.5), (-0.98, -0.3, 0.44), (0.98, -0.3, 0.44))):
        puff = 0.05 if state == "working" and (i + frame) % 2 else 0.0
        ball((x, 0.16, z), (r + puff, (r + puff) * 0.8, r + puff), skin)
    for side in (-1, 1):
        ball((side * 0.42, -0.2, -1.02), (0.28, 0.34, 0.24), deep)
    box((0, -0.74, 0.12), (0.74, 0.08, 0.52), "101a33", 0.26)
    ink, y = "ffffff", -0.86
    if state == "working":
        stroke([(-0.46, y, 0.34), (-0.22, y, 0.14), (-0.46, y, -0.06)], ink, 0.055, 2.2)
        stroke([(0.02, y, -0.06), (0.44 if frame else 0.24, y, -0.06)], "7ff7de", 0.055, 2.4)
    else:
        glow = {"waiting": "ffc02e", "done": "7ff7a0", "nodata": "8fa3d8"}.get(state, ink)
        face(state, frame, 0.2, y, 0.33, glow, 2.2, low=0.36, size=0.9)
    if state == "working":
        paws(state, frame, deep, spread=0.5)


MASCOTS = {
    "pixel_crab": pixel_crab,
    "code_cloud": code_cloud,
    "cat": lambda s, f: cat(s, f, "f29b45", "fff0dc", "f59aa5", stripes="c96a1e"),
    "cat_black": lambda s, f: cat(s, f, "3b3944", "5a5766", "e78c9c", eyes="ffd84a"),
    "cat_grey": lambda s, f: cat(s, f, "8f97a8", "eef0f5", "f0a0ac", stripes="5b6273"),
    "cat_chonk": lambda s, f: cat(s, f, "ead9c2", "fffaf0", "f59aa5", stripes="b89370", fat=True),
    "cat_hacker": hacker_cat,
    "shiba": lambda s, f: dog(s, f, "e39a4c", "fff3e2", "c97b30", floppy=False),
    "puppy": lambda s, f: dog(s, f, "c49062", "f3dcc0", "6e4529", floppy=True),
    "capybara": capybara,
    "panda": panda,
    "frog": frog,
    "penguin": penguin,
    "axolotl": axolotl,
    "fox": fox,
    "blob": lambda s, f: blob(s, f, "ff7ab8"),
    "cloud": lambda s, f: blob(s, f, "5fd0a0", "cloud"),
    "ghost": ghost,
    "jelly": jelly,
    "robot": robot,
    "terminal": terminal,
    "voxel": voxel,
}


def extras(state, frame):
    """What floats beside the head and tells the state apart at a glance."""
    front = -1.6
    if state == "waiting":
        z = 1.28 + (0.14 if frame else 0.0)
        ball((1.3, front, z), (0.42, 0.1, 0.42), "ffbe1f", 0.6)
        box((1.3, front - 0.14, z + 0.08), (0.075, 0.03, 0.17), "3b2a05", 0.05)
        ball((1.3, front - 0.14, z - 0.22), 0.085, "3b2a05")
    elif state == "done":
        places = ((1.38, 1.3, 0.3), (-1.42, 1.0, 0.2), (1.55, 0.35, 0.14))
        for i, (x, z, r) in enumerate(places):
            r *= 1.0 if (i + frame) % 2 else 0.65
            for sx, sz in ((r, r * 0.22), (r * 0.22, r)):
                ball((x, front, z), (sx, 0.06, sz), "ffe14a", 1.5)
    elif state == "nodata":
        up = 0.16 if frame else 0.0
        for x, z, r in ((1.05, 1.05, 0.22), (1.48, 1.45, 0.16)):
            z += up
            for a, b in (((-r, r), (r, r)), ((r, r), (-r, -r)), ((-r, -r), (r, -r))):
                stroke([(x + a[0], front, z + a[1]), (x + b[0], front, z + b[1])], "c3cde0", 0.05, 0.4)


def scene():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    s = bpy.context.scene
    engines = [e.identifier for e in s.render.bl_rna.properties["engine"].enum_items]
    s.render.engine = next(e for e in ("BLENDER_EEVEE_NEXT", "BLENDER_EEVEE") if e in engines)
    s.render.resolution_x = s.render.resolution_y = SIZE
    s.render.film_transparent = True
    s.render.image_settings.file_format = "PNG"
    s.render.image_settings.color_mode = "RGBA"
    s.render.image_settings.compression = 100
    s.render.dither_intensity = 0.0
    s.view_settings.view_transform = "Standard"

    camera = bpy.data.cameras.new("camera")
    camera.type = "ORTHO"
    camera.ortho_scale = 3.75
    eye = bpy.data.objects.new("camera", camera)
    eye.location = (0, -10, 1.25)
    eye.rotation_euler = (math.radians(90 - 6.6), 0, 0)
    s.collection.objects.link(eye)
    s.camera = eye

    world = bpy.data.worlds.new("world")
    world.use_nodes = True
    back = world.node_tree.nodes["Background"]
    back.inputs["Color"].default_value = (1, 1, 1, 1)
    back.inputs["Strength"].default_value = 0.42
    s.world = world
    # A key light from the upper left and a rim from behind, so dark fur reads on black.
    for energy, turn in ((2.3, (48, -32, 0)), (0.6, (60, 45, 0)), (3.5, (-55, 30, 0))):
        light = bpy.data.lights.new("sun", "SUN")
        light.energy = energy
        light.angle = math.radians(40)
        lamp = bpy.data.objects.new("sun", light)
        lamp.rotation_euler = tuple(math.radians(a) for a in turn)
        s.collection.objects.link(lamp)


def main():
    wanted = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else list(MASCOTS)
    OUT.mkdir(parents=True, exist_ok=True)
    for name in wanted:
        for state in STATES:
            for frame in (0, 1):
                scene()
                MASCOTS[name](state, frame)
                extras(state, frame)
                bpy.context.scene.render.filepath = str(OUT / f"{name}-{state}-{frame}.png")
                bpy.ops.render.render(write_still=True)
    print("done")


main()
