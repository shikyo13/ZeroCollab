"""Renders the console look's jog wheel. The app draws its other parts itself.

usage: blender --background --factory-startup --python art/console.py -- OUTDIR

The wheel is rendered from straight above on a transparent ground, lit from
the top of the screen, and saved as OUTDIR/jog.png.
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


OUT.mkdir(parents=True, exist_ok=True)
jog(reset())
