@group(0) @binding(5) var<storage, read> instances: array<Instance>;

const PI: f32 = 3.14159265;

struct VertexOut {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
}

@vertex
fn vs_main(
    @location(3) index: u32,
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
) -> VertexOut {
    let instance = instances[index];
    let world = instance.model * vec4(position, 1.0);
    var out: VertexOut;
    out.clip_position = globals.view_proj * world;
    out.position = world.xyz;
    out.normal = instance.normal * normal;
    out.uv = material_uv(uv);
    return out;
}

fn bump(normal: vec3<f32>, position: vec3<f32>, uv: vec2<f32>, texel: vec3<f32>) -> vec3<f32> {
    let dp1 = dpdx(position);
    let dp2 = dpdy(position);
    let duv1 = dpdx(uv);
    let duv2 = dpdy(uv);
    let a = cross(dp2, normal);
    let b = cross(normal, dp1);
    let side = sign(dot(dp1, a));
    let tangent = (a * duv1.x + b * duv2.x) * side;
    let bitangent = -(a * duv1.y + b * duv2.y) * side;
    let longest = max(dot(tangent, tangent), dot(bitangent, bitangent));
    if longest <= 0.0 {
        return normal;
    }
    let scale = inverseSqrt(longest);
    let n = (texel * 2.0 - 1.0) * vec3(material.normal_scale, material.normal_scale, 1.0);
    return normalize(tangent * scale * n.x + bitangent * scale * n.y + normal * n.z);
}

struct Surface {
    position: vec3<f32>,
    flat_normal: vec3<f32>,
    normal: vec3<f32>,
    view: vec3<f32>,
    diffuse: vec3<f32>,
    f0: vec3<f32>,
    roughness: f32,
}

fn reflected(s: Surface, to_light: vec3<f32>) -> vec3<f32> {
    let n_l = dot(s.normal, to_light);
    if n_l <= 0.0 {
        return vec3(0.0);
    }
    let halfway = normalize(to_light + s.view);
    let n_v = max(dot(s.normal, s.view), 1e-4);
    let n_h = max(dot(s.normal, halfway), 0.0);
    let v_h = max(dot(s.view, halfway), 0.0);
    let a = s.roughness * s.roughness;
    let a2 = a * a;
    let d = n_h * n_h * (a2 - 1.0) + 1.0;
    let distribution = a2 / (PI * d * d);
    let visibility = 0.5
        / (n_l * sqrt(n_v * n_v * (1.0 - a2) + a2) + n_v * sqrt(n_l * n_l * (1.0 - a2) + a2));
    let fresnel = s.f0 + (1.0 - s.f0) * pow(1.0 - v_h, 5.0);
    return (s.diffuse / PI * (1.0 - fresnel) + distribution * visibility * fresnel) * n_l;
}

fn sun_visibility(s: Surface) -> f32 {
    if globals.sun_shadows == 0u {
        return 1.0;
    }
    let depth = dot(s.position - globals.camera_position, globals.camera_forward);
    var cascade = 0;
    while cascade < 4 && depth > globals.cascade_ends[cascade] {
        cascade++;
    }
    if cascade == 4 {
        return 1.0;
    }
    let offset = s.flat_normal * globals.cascade_texels[cascade] * 1.5;
    let clip = globals.cascades[cascade] * vec4(s.position + offset, 1.0);
    let size = vec2<f32>(textureDimensions(sun_shadow_map));
    let blur = shadow_blur((clip.xy * vec2(0.5, -0.5) + 0.5) * size);
    var lit = 0.0;
    for (var i = 0u; i < 4u; i++) {
        let corner = vec2(i & 1u, i >> 1u);
        lit += blur.weights[corner.x].x * blur.weights[corner.y].y * textureSampleCompareLevel(
            sun_shadow_map,
            shadow_sampler,
            vec2(blur.places[corner.x].x, blur.places[corner.y].y) / size,
            cascade,
            clip.z,
        );
    }
    return lit;
}

struct ShadowBlur {
    places: array<vec2<f32>, 2>,
    weights: array<vec2<f32>, 2>,
}

fn shadow_blur(place: vec2<f32>) -> ShadowBlur {
    let first = floor(place - 0.5) + 0.5;
    let part = place - first;
    let low = 2.0 - part;
    let high = 1.0 + part;
    return ShadowBlur(
        array(first - 1.0 + 1.0 / low, first + 1.0 + part / high),
        array(low / 3.0, high / 3.0),
    );
}

fn point_visibility(light: PointLight, s: Surface) -> f32 {
    if light.shadow < 0 {
        return 1.0;
    }
    let size = f32(textureDimensions(point_shadow_maps).x);
    var ray = s.position - light.position;
    let texel = 2.0 * max(abs(ray.x), max(abs(ray.y), abs(ray.z))) / size;
    ray += s.flat_normal * texel * 2.0;
    let depth = max(abs(ray.x), max(abs(ray.y), abs(ray.z)));
    let reference = globals.point_shadow_near / depth;

    let along_x = abs(ray.x) == depth;
    let along_y = !along_x && abs(ray.y) == depth;
    let on_face = select(select(ray.xy, ray.xz, along_y), ray.yz, along_x);
    let blur = shadow_blur((on_face / depth * 0.5 + 0.5) * size);
    var lit = 0.0;
    for (var i = 0u; i < 4u; i++) {
        let corner = vec2(i & 1u, i >> 1u);
        let place = vec2(blur.places[corner.x].x, blur.places[corner.y].y) / size;
        let side = (place * 2.0 - 1.0) * depth;
        var direction = vec3(side, ray.z);
        if along_x {
            direction = vec3(ray.x, side);
        } else if along_y {
            direction = vec3(side.x, ray.y, side.y);
        }
        lit += blur.weights[corner.x].x * blur.weights[corner.y].y * textureSampleCompareLevel(
            point_shadow_maps,
            shadow_sampler,
            direction * vec3(1.0, 1.0, -1.0),
            light.shadow,
            reference,
        );
    }
    return lit;
}

fn environment_reflectance(f0: vec3<f32>, roughness: f32, n_v: f32) -> vec3<f32> {
    let r = roughness * vec4(-1.0, -0.0275, -0.572, 0.022) + vec4(1.0, 0.0425, 1.04, -0.04);
    let a = min(r.x * r.x, exp2(-9.28 * n_v)) * r.x + r.y;
    let ab = vec2(-1.04, 1.04) * a + r.zw;
    return f0 * ab.x + ab.y;
}

fn base_color(uv: vec2<f32>) -> vec4<f32> {
    return textureSample(base_color_map, material_sampler, uv) * material.base_color;
}

@fragment
fn fs_opaque(in: VertexOut) -> @location(0) vec4<f32> {
    return shade(in, base_color(in.uv));
}

@fragment
fn fs_masked(in: VertexOut) -> @location(0) vec4<f32> {
    let base = base_color(in.uv);
    if base.a < material.alpha_cutoff {
        discard;
    }
    return shade(in, base);
}

fn shade(in: VertexOut, base: vec4<f32>) -> vec4<f32> {
    let metallic_roughness = textureSample(metallic_roughness_map, material_sampler, in.uv);
    let normal_texel = textureSample(normal_map, material_sampler, in.uv).xyz;
    let occlusion_texel = textureSample(occlusion_map, material_sampler, in.uv).r;
    let emissive = textureSample(emissive_map, material_sampler, in.uv).rgb * material.emissive;

    var s: Surface;
    s.position = in.position;
    s.view = normalize(globals.camera_position - in.position);
    s.flat_normal = normalize(in.normal);
    if material.double_sided != 0u && dot(s.flat_normal, s.view) < 0.0 {
        s.flat_normal = -s.flat_normal;
    }
    s.normal = s.flat_normal;
    if material.has_normal_map != 0u {
        s.normal = bump(s.flat_normal, in.position, in.uv, normal_texel);
    }
    let metallic = metallic_roughness.b * material.metallic;
    s.roughness = clamp(metallic_roughness.g * material.roughness, 0.045, 1.0);
    s.diffuse = base.rgb * (1.0 - metallic);
    s.f0 = mix(vec3(0.04), base.rgb, metallic);

    var light = emissive;
    let to_sun = -globals.sun_direction;
    if dot(s.normal, to_sun) > 0.0 {
        light += reflected(s, to_sun) * globals.sun_color * sun_visibility(s);
    }
    for (var i = 0u; i < globals.point_light_count; i++) {
        let lamp = point_lights[i];
        let offset = lamp.position - s.position;
        let distance_squared = dot(offset, offset);
        let reach = distance_squared / (lamp.range * lamp.range);
        if reach >= 1.0 {
            continue;
        }
        let to_light = offset * inverseSqrt(distance_squared);
        if dot(s.normal, to_light) <= 0.0 {
            continue;
        }
        let window = 1.0 - reach * reach;
        let falloff = window * window / max(distance_squared, 0.0001);
        light += reflected(s, to_light) * lamp.color * falloff * point_visibility(lamp, s);
    }

    let occlusion = 1.0 + material.occlusion_strength * (occlusion_texel - 1.0);
    let n_v = max(dot(s.normal, s.view), 0.0);
    let ambient = mix(
        globals.ground,
        (globals.horizon + globals.zenith) * 0.5,
        s.normal.y * 0.5 + 0.5,
    );
    let mirrored = mix(
        sky(reflect(-s.view, s.normal), s.roughness + 0.01),
        ambient,
        s.roughness * s.roughness,
    );
    let reflectance = environment_reflectance(s.f0, s.roughness, n_v);
    light += (ambient * s.diffuse + mirrored * reflectance) * occlusion;

    return vec4(light * globals.exposure, base.a);
}
