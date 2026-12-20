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

def box(paint, center, size):
    bpy.ops.mesh.primitive_cube_add(size=1, location=center)
    part = bpy.context.object
    part.scale = size
    part.data.materials.append(paint)
    return part

def join(name, parts):
    bpy.ops.object.select_all(action="DESELECT")
    for part in parts:
        part.select_set(True)
    bpy.context.view_layer.objects.active = parts[0]
    bpy.ops.object.join()
    thing = bpy.context.object
    thing.name = thing.data.name = name
    bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)

wood = material("Door wood", (0.22, 0.10, 0.04), 0.0, 0.55)
panel = material("Door panel", (0.32, 0.16, 0.07), 0.0, 0.6)
brass = material("Brass", (0.85, 0.60, 0.25), 1.0, 0.3)
gold = material("Gold", (1.0, 0.72, 0.22), 1.0, 0.25)

parts = [box(wood, (0.5, 0, 1.24), (0.98, 0.06, 2.44))]
for side in (-1, 1):
    for height, size in ((0.65, 0.9), (1.8, 0.95)):
        parts.append(box(panel, (0.5, side * 0.032, height), (0.68, 0.02, size)))
    bpy.ops.mesh.primitive_uv_sphere_add(segments=24, ring_count=12, radius=0.04, location=(0.91, side * 0.075, 1.15))
    bpy.ops.object.shade_smooth()
    knob = bpy.context.object
    knob.data.materials.append(brass)
    parts.append(knob)
join("Door", parts)

bpy.ops.mesh.primitive_cylinder_add(vertices=40, radius=0.24, depth=0.05, rotation=(math.radians(90), 0, 0))
coin = bpy.context.object
coin.data.materials.append(gold)
bpy.ops.mesh.primitive_torus_add(major_radius=0.23, minor_radius=0.035, major_segments=40, minor_segments=10, rotation=(math.radians(90), 0, 0))
rim = bpy.context.object
rim.data.materials.append(gold)
bpy.ops.object.shade_smooth()
join("Coin", [coin, rim])

bpy.ops.export_scene.gltf(filepath=str(ASSETS / "props.glb"), export_format="GLB", export_yup=True)
