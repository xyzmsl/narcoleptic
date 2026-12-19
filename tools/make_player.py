import math
import pathlib

import bpy

ASSETS = pathlib.Path(__file__).resolve().parent.parent / "assets"

bpy.ops.wm.read_factory_settings(use_empty=True)

def material(name, color, metallic, roughness):
    result = bpy.data.materials.new(name)
    result.use_nodes = True
    result.use_backface_culling = True
    shader = next(n for n in result.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
    shader.inputs["Base Color"].default_value = (*color, 1)
    shader.inputs["Metallic"].default_value = metallic
    shader.inputs["Roughness"].default_value = roughness
    return result

suit = material("Suit", (0.9, 0.35, 0.05), 0.0, 0.6)
visor = material("Visor", (0.02, 0.03, 0.05), 0.2, 0.1)
dark = material("Dark", (0.06, 0.06, 0.07), 0.0, 0.8)
parts = []

def add(make, paint, scale=(1, 1, 1), **options):
    make(**options)
    part = bpy.context.object
    part.scale = scale
    part.data.materials.append(paint)
    bpy.ops.object.shade_smooth()
    parts.append(part)

sphere = bpy.ops.mesh.primitive_uv_sphere_add
cylinder = bpy.ops.mesh.primitive_cylinder_add
add(cylinder, suit, radius=0.3, depth=0.7, location=(0, 0, 0.85), vertices=32)
add(sphere, suit, radius=0.3, location=(0, 0, 1.2), segments=32, ring_count=16)
add(sphere, suit, radius=0.3, location=(0, 0, 0.5), segments=32, ring_count=16)
add(sphere, suit, radius=0.26, location=(0, 0, 1.54), segments=32, ring_count=16)
add(sphere, visor, (1, 0.75, 0.6), radius=0.21, location=(0, 0.13, 1.56), segments=32, ring_count=16)
for side in (-1, 1):
    add(sphere, dark, (1, 1.5, 0.8), radius=0.13, location=(side * 0.15, 0.04, 0.105), segments=24, ring_count=12)
    add(sphere, dark, radius=0.09, location=(side * 0.34, 0.06, 0.85), segments=24, ring_count=12)

for part in parts:
    part.select_set(True)
bpy.context.view_layer.objects.active = parts[0]
bpy.ops.object.join()
body = bpy.context.object
body.name = body.data.name = "Player"
bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
bpy.ops.export_scene.gltf(filepath=str(ASSETS / "player.glb"), export_format="GLB", export_yup=True)
