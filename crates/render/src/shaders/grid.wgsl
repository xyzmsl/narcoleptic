struct VertexOut {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) direction: vec3<f32>,
}

struct FragmentOut {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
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

fn lines(place: vec2<f32>, width: vec2<f32>, spacing: f32) -> f32 {
    let nearest = abs(fract(place / spacing - 0.5) - 0.5) * spacing;
    let covered = 1.0 - smoothstep(width * 0.5, width * 1.5, nearest);
    let dense = 1.0 - smoothstep(0.15, 0.5, max(width.x, width.y) / spacing);
    return max(covered.x, covered.y) * dense;
}

@fragment
fn fs_main(in: VertexOut) -> FragmentOut {
    let steepness = select(-1e-6, in.direction.y, abs(in.direction.y) > 1e-6);
    let distance = -globals.camera_position.y / steepness;
    let place = globals.camera_position.xz + in.direction.xz * distance;
    let width = max(fwidth(place), vec2(1e-5));
    if distance <= 0.0 {
        discard;
    }
    var color = vec3(0.6);
    var alpha = max(lines(place, width, 1.0) * 0.25, lines(place, width, 10.0) * 0.6);
    let axes = 1.0 - smoothstep(width * 0.5, width * 2.0, abs(place));
    if axes.y > 0.0 {
        color = mix(color, vec3(0.8, 0.08, 0.08), axes.y);
        alpha = max(alpha, axes.y);
    }
    if axes.x > 0.0 {
        color = mix(color, vec3(0.08, 0.2, 0.9), axes.x);
        alpha = max(alpha, axes.x);
    }
    let clip = globals.view_proj * vec4(place.x, 0.0, place.y, 1.0);
    var out: FragmentOut;
    out.color = vec4(color, alpha * (1.0 - smoothstep(40.0, 120.0, distance)));
    out.depth = clamp(clip.z / clip.w * 1.001, 0.0, 1.0);
    return out;
}
