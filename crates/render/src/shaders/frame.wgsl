struct Globals {
    view_proj: mat4x4<f32>,
    camera_position: vec3<f32>,
    exposure: f32,
    camera_forward: vec3<f32>,
    point_light_count: u32,
    camera_right: vec3<f32>,
    sun_shadows: u32,
    camera_up: vec3<f32>,
    point_shadow_near: f32,
    sun_direction: vec3<f32>,
    sun_color: vec3<f32>,
    zenith: vec3<f32>,
    horizon: vec3<f32>,
    ground: vec3<f32>,
    cascade_ends: vec4<f32>,
    cascade_texels: vec4<f32>,
    cascades: array<mat4x4<f32>, 4>,
}

struct PointLight {
    position: vec3<f32>,
    range: f32,
    color: vec3<f32>,
    shadow: i32,
}

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var<storage, read> point_lights: array<PointLight>;
@group(0) @binding(2) var sun_shadow_map: texture_depth_2d_array;
@group(0) @binding(3) var point_shadow_maps: texture_depth_cube_array;
@group(0) @binding(4) var shadow_sampler: sampler_comparison;

fn sky(direction: vec3<f32>, blur: f32) -> vec3<f32> {
    let above = mix(globals.horizon, globals.zenith, sqrt(max(direction.y, 0.0)));
    return mix(globals.ground, above, smoothstep(-blur, blur, direction.y));
}
