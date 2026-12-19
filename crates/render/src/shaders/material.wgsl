struct Material {
    base_color: vec4<f32>,
    emissive: vec3<f32>,
    metallic: f32,
    uv_x: vec2<f32>,
    uv_y: vec2<f32>,
    uv_offset: vec2<f32>,
    roughness: f32,
    normal_scale: f32,
    occlusion_strength: f32,
    alpha_cutoff: f32,
    double_sided: u32,
    has_normal_map: u32,
}

@group(1) @binding(0) var<uniform> material: Material;
@group(1) @binding(1) var material_sampler: sampler;
@group(1) @binding(2) var base_color_map: texture_2d<f32>;
@group(1) @binding(3) var metallic_roughness_map: texture_2d<f32>;
@group(1) @binding(4) var normal_map: texture_2d<f32>;
@group(1) @binding(5) var occlusion_map: texture_2d<f32>;
@group(1) @binding(6) var emissive_map: texture_2d<f32>;

fn material_uv(uv: vec2<f32>) -> vec2<f32> {
    return material.uv_x * uv.x + material.uv_y * uv.y + material.uv_offset;
}
