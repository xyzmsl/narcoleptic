@group(0) @binding(0) var<uniform> view_proj: mat4x4<f32>;
@group(0) @binding(1) var<storage, read> instances: array<Instance>;

struct VertexOut {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_opaque(
    @location(3) index: u32,
    @location(0) position: vec3<f32>,
) -> @builtin(position) vec4<f32> {
    return view_proj * instances[index].model * vec4(position, 1.0);
}

@vertex
fn vs_masked(
    @location(3) index: u32,
    @location(0) position: vec3<f32>,
    @location(2) uv: vec2<f32>,
) -> VertexOut {
    var out: VertexOut;
    out.clip_position = view_proj * instances[index].model * vec4(position, 1.0);
    out.uv = material_uv(uv);
    return out;
}

@fragment
fn fs_masked(in: VertexOut) {
    let alpha = textureSample(base_color_map, material_sampler, in.uv).a * material.base_color.a;
    if alpha < material.alpha_cutoff {
        discard;
    }
}
