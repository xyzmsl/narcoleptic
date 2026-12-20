@group(0) @binding(0) var hdr: texture_2d<f32>;

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) place: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOut {
    let corner = vec2(f32(index & 1u), f32(index >> 1u)) * 4.0 - 1.0;
    var out: VertexOut;
    out.position = vec4(corner, 0.0, 1.0);
    out.place = corner * vec2(0.5, -0.5) + 0.5;
    return out;
}

fn tonemap(hdr_color: vec3<f32>) -> vec3<f32> {
    let start = 0.8 - 0.04;
    let desaturation = 0.15;
    let low = min(hdr_color.r, min(hdr_color.g, hdr_color.b));
    let color = hdr_color - select(0.04, low - 6.25 * low * low, low < 0.08);
    let peak = max(color.r, max(color.g, color.b));
    if peak < start {
        return color;
    }
    let d = 1.0 - start;
    let new_peak = 1.0 - d * d / (peak + d - start);
    let g = 1.0 - 1.0 / (desaturation * (peak - new_peak) + 1.0);
    return mix(color * new_peak / peak, vec3(new_peak), g);
}

fn to_srgb(linear: vec3<f32>) -> vec3<f32> {
    return select(
        1.055 * pow(linear, vec3(1.0 / 2.4)) - 0.055,
        linear * 12.92,
        linear <= vec3(0.0031308),
    );
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.place * vec2<f32>(textureDimensions(hdr)));
    let color = textureLoad(hdr, pixel, 0).rgb;
    let mapped = to_srgb(clamp(tonemap(max(color, vec3(0.0))), vec3(0.0), vec3(1.0)));
    let noise = fract(52.9829189 * fract(dot(in.position.xy, vec2(0.06711056, 0.00583715)))) - 0.5;
    return vec4(mapped + noise / 255.0, 1.0);
}
