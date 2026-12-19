import math
import pathlib

import bpy
import numpy as np

ASSETS = pathlib.Path(__file__).resolve().parent.parent / "assets"
SIZE = 512

bpy.ops.wm.read_factory_settings(use_empty=True)
rng = np.random.default_rng(7)

def image(name, rgb, alpha=None, data=False):
    pixels = np.ones((SIZE, SIZE, 4), np.float32)
    pixels[..., :3] = rgb
    if alpha is not None:
        pixels[..., 3] = alpha
    result = bpy.data.images.new(name, SIZE, SIZE, alpha=alpha is not None)
    if data:
        result.colorspace_settings.name = "Non-Color"
    result.pixels.foreach_set(pixels.ravel())
    result.pack()
    return result

def normals(height, strength):
    dy, dx = np.gradient(height)
    n = np.dstack([-dx * strength, -dy * strength, np.ones_like(height)])
    return n / np.linalg.norm(n, axis=2, keepdims=True) * 0.5 + 0.5

def smooth_noise(cells):
    grid = rng.random((cells, cells))
    t = np.arange(SIZE) * cells / SIZE
    i = t.astype(int)
    f = t - i
    f = f * f * (3 - 2 * f)
    j = (i + 1) % cells
    fy, fx = f[:, None], f[None, :]
    top = grid[np.ix_(i, i)] * (1 - fx) + grid[np.ix_(i, j)] * fx
    bottom = grid[np.ix_(j, i)] * (1 - fx) + grid[np.ix_(j, j)] * fx
    return top * (1 - fy) + bottom * fy

def blocks(columns, rows, stagger, gap):
    y, x = np.mgrid[0:SIZE, 0:SIZE] / SIZE
    row = np.floor(y * rows).astype(int)
    u = x * columns + (row % 2) * stagger
    column = np.floor(u).astype(int) % columns
    du = np.minimum(u % 1, 1 - u % 1) / columns
    dv = np.minimum(y * rows % 1, 1 - y * rows % 1) / rows
    height = np.clip(np.minimum(du, dv) / gap, 0, 1)
    return height, rng.random((rows, columns))[row, column]

def material(name, color=(0.8, 0.8, 0.8), metallic=0.0, roughness=0.5, **options):
    result = bpy.data.materials.new(name)
    result.use_nodes = True
    result.use_backface_culling = not options.get("double_sided", False)
    nodes, links = result.node_tree.nodes, result.node_tree.links
    shader = next(n for n in nodes if n.type == "BSDF_PRINCIPLED")
    shader.inputs["Base Color"].default_value = (*color, 1)
    shader.inputs["Metallic"].default_value = metallic
    shader.inputs["Roughness"].default_value = roughness
    shader.inputs["Alpha"].default_value = options.get("alpha", 1.0)
    if "glow" in options:
        shader.inputs["Emission Color"].default_value = (*color, 1)
        shader.inputs["Emission Strength"].default_value = options["glow"]

    def texture(img):
        node = nodes.new("ShaderNodeTexImage")
        node.image = img
        return node

    if "base" in options:
        base = texture(options["base"])
        links.new(base.outputs["Color"], shader.inputs["Base Color"])
        if options.get("cutout"):
            cut = nodes.new("ShaderNodeMath")
            cut.operation = "GREATER_THAN"
            cut.inputs[1].default_value = 0.5
            links.new(base.outputs["Alpha"], cut.inputs[0])
            links.new(cut.outputs[0], shader.inputs["Alpha"])
    if "rough" in options:
        split = nodes.new("ShaderNodeSeparateColor")
        links.new(texture(options["rough"]).outputs["Color"], split.inputs[0])
        links.new(split.outputs["Green"], shader.inputs["Roughness"])
    if "normal" in options:
        bump = nodes.new("ShaderNodeNormalMap")
        links.new(texture(options["normal"]).outputs["Color"], bump.inputs["Color"])
        links.new(bump.outputs["Normal"], shader.inputs["Normal"])
    return result

def finish(name, mat, smooth=False):
    thing = bpy.context.object
    thing.name = name
    thing.data.materials.append(mat)
    if smooth:
        bpy.ops.object.shade_smooth()
    return thing

def box(name, mat, center, size, tile=None, turn=0.0):
    bpy.ops.mesh.primitive_cube_add(size=1, location=center, rotation=(0, 0, turn))
    thing = bpy.context.object
    thing.scale = size
    bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)
    if tile:
        uv = thing.data.uv_layers.active.data
        for polygon in thing.data.polygons:
            axis = max(range(3), key=lambda i: abs(polygon.normal[i]))
            u, v = [(1, 2), (0, 2), (0, 1)][axis]
            for loop in polygon.loop_indices:
                p = thing.data.vertices[thing.data.loops[loop].vertex_index].co
                uv[loop].uv = (p[u] / tile, p[v] / tile)
    return finish(name, mat)

grain = smooth_noise(64)[..., None]
patches = smooth_noise(6)[..., None]

height, shade = blocks(4, 4, 0.0, 0.012)
stone = (0.30 + 0.16 * shade[..., None]) * np.array([1.0, 0.95, 0.86])
stone = stone * (0.82 + 0.18 * grain) * (0.8 + 0.3 * patches)
stone = np.where(height[..., None] < 0.5, 0.13, stone)
paving = material(
    "Paving",
    base=image("paving", stone),
    normal=image("paving_normal", normals(height + 0.12 * grain[..., 0], 2.0), data=True),
    rough=image("paving_rough", np.dstack([height * 0] + [0.95 - 0.5 * patches[..., 0] * height] + [height * 0]), data=True),
)

height, shade = blocks(4, 8, 0.5, 0.010)
clay = (0.55 + 0.45 * shade[..., None]) * np.array([0.52, 0.20, 0.13])
clay = clay * (0.75 + 0.25 * grain)
clay = np.where(height[..., None] < 0.5, np.array([0.42, 0.39, 0.35]), clay)
brick = material(
    "Brick",
    base=image("brick", clay),
    normal=image("brick_normal", normals(height + 0.2 * grain[..., 0], 2.5), data=True),
    roughness=0.85,
)

y, x = np.mgrid[0:SIZE, 0:SIZE] / SIZE
a, b = (x + y) * 6 % 1, (x - y) * 6 % 1
wire = np.maximum(np.abs(a - 0.5), np.abs(b - 0.5)) > 0.42
fence = material(
    "Fence",
    base=image("fence", np.full((SIZE, SIZE, 3), 0.25), alpha=wire.astype(np.float32)),
    metallic=0.6,
    roughness=0.5,
    cutout=True,
    double_sided=True,
)

plaster = material("Plaster", (0.78, 0.72, 0.62), roughness=0.9)
wood = material("Wood", (0.30, 0.16, 0.08), roughness=0.6)
glass = material("Glass", (0.25, 0.65, 0.75), roughness=0.05, alpha=0.3, double_sided=True)

box("Ground", paving, (0, 0, -0.25), (24, 24, 0.5), tile=4)
box("Wall north", brick, (0, 12.25, 1.5), (25, 0.5, 4), tile=2)
box("Wall west", brick, (-12.25, 0, 1.5), (0.5, 24, 4), tile=2)

box("House back", brick, (-6, 10, 1.75), (8, 0.3, 3.5), tile=2)
box("House left", brick, (-9.85, 7, 1.75), (0.3, 5.7, 3.5), tile=2)
box("House right", brick, (-2.15, 7, 1.75), (0.3, 5.7, 3.5), tile=2)
box("House front left", brick, (-8.5, 4, 1.75), (3, 0.3, 3.5), tile=2)
box("House front right", brick, (-4.0, 4, 0.5), (4, 0.3, 1.0), tile=2)
box("House window side", brick, (-2.35, 4, 1.75), (0.7, 0.3, 1.5), tile=2)
box("House window post", brick, (-5.6, 4, 1.75), (0.8, 0.3, 1.5), tile=2)
box("House lintel", brick, (-4.5, 4, 3.0), (5, 0.3, 1.0), tile=2)
box("House roof", plaster, (-6, 7, 3.65), (8.8, 7.0, 0.3))
box("Window", glass, (-3.95, 4, 1.75), (2.5, 0.04, 1.5))

for i in range(5):
    x = -2 + i * 3.2
    box(f"Plinth {i}", plaster, (x + 1, 9.5, 0.2), (1.0, 1.0, 0.4))
    bpy.ops.mesh.primitive_cylinder_add(vertices=48, radius=0.34, depth=3, location=(x + 1, 9.5, 1.9))
    column = finish(f"Column {i}", plaster, smooth=True)
    bpy.ops.object.shade_smooth_by_angle(angle=math.radians(40))
box("Beam", plaster, (5.4, 9.5, 3.6), (14.2, 0.9, 0.4))

for i in range(6):
    for metal in (0, 1):
        color = (0.95, 0.64, 0.30) if metal else (0.65, 0.05, 0.06)
        ball = material(f"Ball {metal}{i}", color, metallic=metal, roughness=0.05 + i * 0.18)
        bpy.ops.mesh.primitive_uv_sphere_add(
            segments=48, ring_count=24, radius=0.45, location=(1.0 + i * 1.2, 2.2 - metal * 1.3, 0.45)
        )
        finish(f"Ball {metal}{i}", ball, smooth=True)

bpy.ops.mesh.primitive_monkey_add(size=2.2, location=(3.5, 5.8, 1.5), rotation=(math.radians(-18), 0, 0))
finish("Suzanne", material("Jade", (0.12, 0.42, 0.25), roughness=0.3), smooth=True).modifiers.new(
    "Smooth", "SUBSURF"
).levels = 2

for i, (px, py, pz, turn) in enumerate(
    [(-7.5, -2, 0.5, 0.3), (-6.3, -2.4, 0.5, -0.2), (-7.0, -2.1, 1.5, 0.7), (8.5, 5, 0.5, 0.5)]
):
    box(f"Crate {i}", wood, (px, py, pz), (1, 1, 1), turn=turn)

bpy.ops.mesh.primitive_plane_add(size=1, location=(9.5, -1, 1.0), rotation=(math.radians(90), 0, math.radians(90)))
panel = finish("Fence", fence)
panel.scale = (6, 2, 1)
for loop in panel.data.uv_layers.active.data:
    loop.uv.x *= 3

bpy.ops.object.light_add(type="SUN", rotation=(math.radians(50), math.radians(8), math.radians(-35)))
bpy.context.object.data.energy = 3.0
bpy.context.object.data.color = (1.0, 0.93, 0.82)
for name, place, color, power in [
    ("House lamp", (-6, 7, 2.6), (1.0, 0.62, 0.28), 350),
    ("Blue lamp", (-10.5, -6, 1.6), (0.25, 0.45, 1.0), 250),
    ("Pink lamp", (9, 7.6, 1.2), (1.0, 0.25, 0.55), 250),
]:
    bpy.ops.object.light_add(type="POINT", location=place)
    bpy.context.object.name = name
    bpy.context.object.data.energy = power
    bpy.context.object.data.color = color
    bpy.ops.mesh.primitive_uv_sphere_add(segments=24, ring_count=12, radius=0.1, location=(place[0], place[1], place[2] + 0.35))
    finish(f"{name} bulb", material(name, color, glow=6), smooth=True)

bpy.ops.object.camera_add(location=(8.5, -10.5, 4.2), rotation=(math.radians(76), 0, math.radians(33)))
bpy.context.object.data.angle = math.radians(65)
bpy.context.scene.camera = bpy.context.object

ASSETS.mkdir(exist_ok=True)
bpy.ops.wm.save_as_mainfile(filepath=str(ASSETS / "demo.blend"), compress=True)
bpy.ops.export_scene.gltf(
    filepath=str(ASSETS / "demo.glb"), export_lights=True, export_cameras=True, export_apply=True
)
