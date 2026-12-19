struct VertexOut {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) direction: vec3<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOut {
    let corner = vec2(f32(index & 1u), f32(index >> 1u)) * 4.0 - 1.0;
    var out: VertexOut;
    out.clip_position = vec4(corner, 0.0, 1.0);
    out.direction = globals.camera_forward
        + corner.x * globals.camera_right
        + corner.y * globals.camera_up;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let direction = normalize(in.direction);
    let towards_sun = dot(direction, -globals.sun_direction);
    let disc = smoothstep(0.99988, 0.99993, towards_sun) * 40.0
        + pow(max(towards_sun, 0.0), 600.0) * 0.4;
    let light = sky(direction, 0.01) + globals.sun_color * disc;
    return vec4(light * globals.exposure, 1.0);
}
