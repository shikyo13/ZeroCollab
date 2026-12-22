"""Renders the console look's hardware: knob, fader cap, screw, lens ring,
lens glass, lever switch, jog wheel and key cap.

usage: blender --background --factory-startup --python art/console.py -- OUTDIR

Each part is rendered from straight above on a transparent ground, lit from
the top of the screen, and saved as OUTDIR/NAME.png. Parts that take a colour
in the app (the key cap) are rendered in neutral grey and tinted when drawn.
"""

import math
import sys
from pathlib import Path

import bmesh
import bpy

# Pixels per Blender unit. One unit is one part-width.
SAMPLES = 160
OUT = Path(sys.argv[sys.argv.index("--") + 1])


def reset():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.samples = SAMPLES
    scene.cycles.use_denoising = True
    prefs = bpy.context.preferences.addons["cycles"].preferences
    for kind in ("OPTIX", "CUDA"):
        try:
            prefs.compute_device_type = kind
            prefs.get_devices()
            for device in prefs.devices:
                device.use = device.type != "CPU"
            scene.cycles.device = "GPU"
            break
        except TypeError:
            continue
    scene.render.film_transparent = True
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGBA"
    scene.view_settings.view_transform = "Standard"
    world = bpy.data.worlds.new("Room")
    scene.world = world
    world.use_nodes = True
    world.node_tree.nodes["Background"].inputs[0].default_value = (0.62, 0.65, 0.7, 1)
    world.node_tree.nodes["Background"].inputs[1].default_value = 0.55
    return scene


def light(location, size, power):
    data = bpy.data.lights.new("Softbox", "AREA")
    data.shape = "RECTANGLE"
    data.size, data.size_y = size
    data.energy = power
    lamp = bpy.data.objects.new("Softbox", data)
    lamp.location = location
    direction = -lamp.location
    lamp.rotation_euler = direction.to_track_quat("-Z", "Y").to_euler()
    bpy.context.collection.objects.link(lamp)


def shoot(scene, name, width, height, span):
    """Renders `span` units across at width x height pixels."""
    data = bpy.data.cameras.new("Above")
    data.type = "ORTHO"
    data.ortho_scale = span * max(1, height / width)
    camera = bpy.data.objects.new("Above", data)
    camera.location = (0, 0, 10)
    bpy.context.collection.objects.link(camera)
    scene.camera = camera
    scene.render.resolution_x = width
    scene.render.resolution_y = height
    scene.render.filepath = str(OUT / f"{name}.png")
    light((0, 3.2, 4.0), (4.5, 1.6), 260)
    light((-2.6, -1.2, 3.5), (1.2, 2.4), 45)
    bpy.ops.render.render(write_still=True)


def material(name, colour, metallic=0.0, roughness=0.5, coat=0.0):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    b = m.node_tree.nodes["Principled BSDF"]
    b.inputs["Base Color"].default_value = (*colour, 1)
    b.inputs["Metallic"].default_value = metallic
    b.inputs["Roughness"].default_value = roughness
    b.inputs["Coat Weight"].default_value = coat
    b.inputs["Coat Roughness"].default_value = 0.08
    return m


def smooth(obj, angle=35):
    for polygon in obj.data.polygons:
        polygon.use_smooth = True
    bpy.context.view_layer.objects.active = obj
    obj.select_set(True)
    bpy.ops.object.shade_auto_smooth(angle=math.radians(angle))
    obj.select_set(False)
    return obj


def lathe(name, profile, mat, ridges=0, depth=0.0, steps=360):
    """Spins (radius, height) points around Z, with optional knurling."""
    mesh = bpy.data.meshes.new(name)
    bm = bmesh.new()
    rings = []
    for radius, z, knurl in profile:
        ring = []
        for i in range(steps):
            a = 2 * math.pi * i / steps
            r = radius
            if ridges and knurl:
                r -= depth * (0.5 - 0.5 * math.cos(a * ridges)) ** 2
            ring.append(bm.verts.new((r * math.cos(a), r * math.sin(a), z)))
        rings.append(ring)
    for a, b in zip(rings, rings[1:]):
        for i in range(steps):
            j = (i + 1) % steps
            bm.faces.new((a[i], a[j], b[j], b[i]))
    if profile[-1][0] < 0.02:
        bm.faces.new(rings[-1])
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(mesh)
    bm.free()
    obj = bpy.data.objects.new(name, mesh)
    obj.data.materials.append(mat)
    bpy.context.collection.objects.link(obj)
    return smooth(obj)


def box(name, size, location, mat, bevel=0.03, segments=6):
    bpy.ops.mesh.primitive_cube_add(size=1, location=location)
    obj = bpy.context.object
    obj.name = name
    obj.scale = size
    bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)
    edge = obj.modifiers.new("Bevel", "BEVEL")
    edge.width = bevel
    edge.segments = segments
    obj.data.materials.append(mat)
    return smooth(obj)


def knob(scene):
    rubber = material("Rubber", (0.022, 0.023, 0.026), 0.0, 0.46)
    cap = material("Cap", (0.06, 0.062, 0.068), 0.85, 0.32)
    lathe("Skirt", [(0.47, 0, 1), (0.47, 0.34, 1), (0.45, 0.4, 1), (0.40, 0.43, 0)],
          rubber, ridges=60, depth=0.016, steps=1200)
    lathe("Top", [(0.405, 0.40, 0), (0.40, 0.455, 0), (0.38, 0.47, 0), (0.2, 0.445, 0), (0.001, 0.438, 0)], cap)
    shoot(scene, "knob", 256, 256, 1.0)


def fader(scene):
    body = material("Body", (0.03, 0.031, 0.034), 0.1, 0.38)
    white = material("Line", (0.9, 0.9, 0.88), 0.0, 0.4)
    box("Base", (0.92, 0.62, 0.2), (0, 0, 0.1), body, 0.05)
    for i in range(7):
        y = (i - 3) * 0.078
        z = 0.24 + 0.06 * (abs(i - 3) / 3) ** 2
        box("Rib", (0.88, 0.05, 0.12), (0, y, z), white if i == 3 else body, 0.014, 4)
    shoot(scene, "fader", 192, 132, 1.0)


def screw(scene):
    steel = material("Steel", (0.62, 0.62, 0.63), 1.0, 0.26)
    dark = material("Slot", (0.02, 0.02, 0.02), 0.2, 0.7)
    lathe("Head", [(0.46, 0, 0), (0.46, 0.06, 0), (0.42, 0.12, 0), (0.3, 0.16, 0), (0.001, 0.18, 0)], steel)
    for turn in (0.5, 0.5 + math.pi / 2):
        slot = box("Slot", (0.44, 0.09, 0.08), (0, 0, 0.17), dark, 0.01, 3)
        slot.rotation_euler.z = turn
    shoot(scene, "screw", 64, 64, 1.0)


def lens(scene):
    steel = material("Ring", (0.60, 0.61, 0.63), 1.0, 0.22)
    inner = material("Barrel", (0.012, 0.012, 0.014), 0.3, 0.35)
    lathe("Ring", [(0.492, 0, 0), (0.492, 0.07, 0), (0.478, 0.1, 0), (0.452, 0.105, 0), (0.43, 0.08, 0), (0.424, 0.0, 0)], steel)
    lathe("Barrel", [(0.426, 0.05, 0), (0.41, 0.03, 0), (0.392, -0.12, 0)], inner)
    shoot(scene, "lens", 512, 512, 1.0)


def lever(scene, on):
    well = material("Well", (0.01, 0.01, 0.011), 0.1, 0.55)
    chrome = material("Chrome", (0.75, 0.76, 0.78), 1.0, 0.16)
    frame = material("Frame", (0.55, 0.56, 0.58), 1.0, 0.3)
    side = 1 if on else -1
    box("Frame", (0.62, 1.12, 0.06), (0, 0, 0.0), frame, 0.028)
    box("Well", (0.5, 1.0, 0.07), (0, 0, 0.005), well, 0.03)
    bpy.ops.mesh.primitive_cone_add(vertices=96, radius1=0.12, radius2=0.19, depth=0.62, location=(0, side * 0.12, 0.3))
    arm = bpy.context.object
    arm.rotation_euler.x = -side * math.radians(48)
    arm.data.materials.append(chrome)
    smooth(arm)
    bpy.ops.mesh.primitive_uv_sphere_add(segments=96, ring_count=48, radius=0.2, location=(0, side * 0.29, 0.5))
    ball = bpy.context.object
    ball.data.materials.append(chrome)
    smooth(ball)
    shoot(scene, "lever-on" if on else "lever-off", 88, 152, 0.7)


def jog(scene):
    rubber = material("Rim", (0.025, 0.026, 0.029), 0.0, 0.42)
    plate = material("Plate", (0.13, 0.135, 0.145), 0.9, 0.3)
    lathe("Rim", [(0.49, 0, 1), (0.49, 0.1, 1), (0.475, 0.13, 1), (0.42, 0.14, 0), (0.41, 0.11, 0)],
          rubber, ridges=72, depth=0.022, steps=1440)
    lathe("Plate", [(0.412, 0.1, 0), (0.4, 0.115, 0), (0.18, 0.1, 0), (0.17, 0.12, 0), (0.001, 0.125, 0)], plate)
    bpy.ops.mesh.primitive_uv_sphere_add(segments=96, ring_count=48, radius=0.06, location=(0, 0.3, 0.115))
    dimple = bpy.context.object
    dimple.scale.z = 0.35
    dimple.data.materials.append(material("Dimple", (0.62, 0.63, 0.65), 1.0, 0.2))
    smooth(dimple)
    shoot(scene, "jog", 512, 512, 1.0)


def key(scene):
    """A key cap with a shallow dish, drawn as nine stretched slices."""
    plastic = material("Plastic", (0.42, 0.42, 0.42), 0.0, 0.5)
    mesh = bpy.data.meshes.new("Cap")
    bm = bmesh.new()
    n = 96
    # Half extents of the skirt, the shoulder and the dished face.
    layers = [(0.485, 0.0), (0.478, 0.12), (0.462, 0.17), (0.43, 0.19), (0.39, 0.178), (0.30, 0.165)]
    rings = []
    for half, z in layers:
        corner = 0.075 if half > 0.44 else 0.06
        ring = []
        for q in range(4):
            cx = (half - corner) * (1 if q in (0, 3) else -1)
            cy = (half - corner) * (1 if q in (0, 1) else -1)
            for i in range(n // 4 + 1):
                a = q * math.pi / 2 + i / (n // 4) * math.pi / 2
                ring.append(bm.verts.new((cx + corner * math.cos(a), cy + corner * math.sin(a), z)))
        rings.append(ring)
    for a, b in zip(rings, rings[1:]):
        for i in range(len(a)):
            j = (i + 1) % len(a)
            bm.faces.new((a[i], a[j], b[j], b[i]))
    bm.faces.new(rings[-1])
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(mesh)
    bm.free()
    obj = bpy.data.objects.new("Cap", mesh)
    obj.data.materials.append(plastic)
    bpy.context.collection.objects.link(obj)
    smooth(obj, 60)
    shoot(scene, "key", 192, 192, 1.0)


OUT.mkdir(parents=True, exist_ok=True)
for part in (
    knob,
    fader,
    screw,
    lens,
    lambda s: lever(s, True),
    lambda s: lever(s, False),
    jog,
    key,
):
    part(reset())
print("rendered", sorted(p.name for p in OUT.glob("*.png")))
