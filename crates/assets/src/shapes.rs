use std::f32::consts::{PI, TAU};

use glam::{Affine2, Vec2, Vec3, Vec4};

use crate::{Image, Material, Mesh, MeshPart, Model, Texture, Vertex};

pub const FILE: &str = "shapes";

const SIDES: u32 = 32;
const RINGS: u32 = 16;
const PERSON_HEIGHT: f32 = 1.8;
const PERSON_RADIUS: f32 = 0.35;
const FLOOR: Vec3 = Vec3::new(40.0, 1.0, 40.0);

pub(crate) fn model() -> Model {
    let material = |color: f32| Material {
        base_color: Vec4::new(color, color, color, 1.0),
        roughness: 0.9,
        ..Default::default()
    };
    let mesh = |name: &str, parts: Vec<MeshPart>| Mesh {
        name: name.to_owned(),
        parts,
    };
    let middle = Vec3::Y * PERSON_HEIGHT * 0.5;
    let visor = Vec3::new(0.0, PERSON_HEIGHT - 0.3, -PERSON_RADIUS + 0.04);
    let checkered = Material {
        uv_transform: Affine2::from_scale(Vec2::splat(0.5)),
        base_color_texture: Some(0),
        ..material(1.0)
    };
    let (dark, light) = ([110, 112, 118, 255], [128, 130, 136, 255]);
    Model {
        images: vec![Image {
            width: 2,
            height: 2,
            pixels: [dark, light, light, dark].concat(),
        }],
        textures: vec![Texture {
            pixelated: true,
            ..Default::default()
        }],
        materials: vec![
            material(0.35),
            material(0.05),
            checkered,
            Material {
                base_color: Vec4::new(1.0, 0.62, 0.12, 1.0),
                metallic: 1.0,
                roughness: 0.35,
                ..Default::default()
            },
        ],
        meshes: vec![
            mesh("Box", vec![cuboid(Vec3::ZERO, Vec3::ONE, 0)]),
            mesh("Sphere", vec![capsule(Vec3::ZERO, 0.5, 1.0)]),
            mesh("Cylinder", vec![cone(0.5)]),
            mesh("Cone", vec![cone(0.0)]),
            mesh("Coin", vec![coin()]),
            mesh("Capsule", vec![capsule(Vec3::ZERO, 0.5, 2.0)]),
            mesh("Ramp", vec![ramp()]),
            mesh("Floor", vec![cuboid(Vec3::Y * -0.5, FLOOR, 2)]),
            mesh(
                "Person",
                vec![
                    capsule(middle, PERSON_RADIUS, PERSON_HEIGHT),
                    cuboid(visor, Vec3::new(0.4, 0.14, 0.12), 1),
                ],
            ),
        ],
        ..Default::default()
    }
}

fn face(part: &mut MeshPart, corners: &[Vec3]) {
    let normal = (corners[1] - corners[0])
        .cross(corners[2] - corners[0])
        .normalize();
    let right = if normal.y.abs() > 0.99 {
        Vec3::X
    } else {
        Vec3::Y.cross(normal).normalize()
    };
    let up = normal.cross(right);
    let first = part.vertices.len() as u32;
    part.vertices.extend(corners.iter().map(|&position| Vertex {
        position,
        normal,
        uv: Vec2::new(position.dot(right), -position.dot(up)),
    }));
    for i in 2..corners.len() as u32 {
        part.indices.extend([first, first + i - 1, first + i]);
    }
}

fn cuboid(center: Vec3, size: Vec3, material: usize) -> MeshPart {
    let mut part = MeshPart {
        material,
        ..Default::default()
    };
    for normal in [
        Vec3::X,
        Vec3::NEG_X,
        Vec3::Y,
        Vec3::NEG_Y,
        Vec3::Z,
        Vec3::NEG_Z,
    ] {
        let side = normal.any_orthonormal_vector();
        let up = normal.cross(side);
        let corners = [-side - up, side - up, side + up, up - side]
            .map(|corner| center + (normal + corner) * 0.5 * size);
        face(&mut part, &corners);
    }
    part
}

fn ramp() -> MeshPart {
    let mut part = MeshPart::default();
    let point = |x: f32, y: f32, z: f32| Vec3::new(x, y, z) * 0.5;
    let (a, b) = (point(-1.0, -1.0, 1.0), point(1.0, -1.0, 1.0));
    let (c, d) = (point(1.0, -1.0, -1.0), point(-1.0, -1.0, -1.0));
    let (e, f) = (point(1.0, 1.0, -1.0), point(-1.0, 1.0, -1.0));
    for corners in [
        &[a, d, c, b][..],
        &[a, b, e, f],
        &[c, d, f, e],
        &[b, c, e],
        &[d, a, f],
    ] {
        face(&mut part, corners);
    }
    part
}

fn cone(top: f32) -> MeshPart {
    let mut part = MeshPart::default();
    let around = |i: u32, radius: f32, y: f32| {
        let angle = (i % SIDES) as f32 / SIDES as f32 * TAU;
        Vec3::new(angle.sin() * radius, y, angle.cos() * radius)
    };
    let slope = 0.5 - top;
    for i in 0..=SIDES {
        let normal = around(i, 1.0, slope).normalize();
        for (radius, y) in [(0.5, -0.5), (top, 0.5)] {
            part.vertices.push(Vertex {
                position: around(i, radius, y),
                normal,
                uv: Vec2::new(i as f32 / SIDES as f32 * PI, 0.5 - y),
            });
        }
    }
    for i in 0..SIDES {
        let a = i * 2;
        part.indices.extend([a, a + 2, a + 3, a, a + 3, a + 1]);
    }
    let bottom: Vec<Vec3> = (0..SIDES).rev().map(|i| around(i, 0.5, -0.5)).collect();
    face(&mut part, &bottom);
    if top > 0.0 {
        let lid: Vec<Vec3> = (0..SIDES).map(|i| around(i, top, 0.5)).collect();
        face(&mut part, &lid);
    }
    part
}

fn coin() -> MeshPart {
    let mut part = cone(0.5);
    for vertex in &mut part.vertices {
        let Vec3 { x, y, z } = vertex.position;
        vertex.position = Vec3::new(x * 0.6, -z * 0.6, y * 0.1);
        let Vec3 { x, y, z } = vertex.normal;
        vertex.normal = Vec3::new(x, -z, y);
    }
    part.material = 3;
    part
}

fn capsule(center: Vec3, radius: f32, height: f32) -> MeshPart {
    let mut part = MeshPart::default();
    let straight = height * 0.5 - radius;
    let rings: Vec<(f32, f32)> = (0..=RINGS)
        .flat_map(|ring| {
            let angle = (ring as f32 / RINGS as f32 - 0.5) * PI;
            let sides: &[f32] = match (ring * 2).cmp(&RINGS) {
                std::cmp::Ordering::Less => &[-1.0],
                std::cmp::Ordering::Equal if straight > 0.0 => &[-1.0, 1.0],
                _ => &[1.0],
            };
            sides.iter().map(move |side| (angle, side * straight))
        })
        .collect();
    for &(angle, offset) in &rings {
        for i in 0..=SIDES {
            let turn = (i % SIDES) as f32 / SIDES as f32 * TAU;
            let normal = Vec3::new(
                turn.sin() * angle.cos(),
                angle.sin(),
                turn.cos() * angle.cos(),
            );
            let position = normal * radius + Vec3::Y * offset;
            part.vertices.push(Vertex {
                position: center + position,
                normal,
                uv: Vec2::new(i as f32 / SIDES as f32 * TAU * radius, -position.y),
            });
        }
    }
    let row = SIDES + 1;
    for ring in 0..rings.len() as u32 - 1 {
        for i in 0..SIDES {
            let a = ring * row + i;
            part.indices
                .extend([a, a + 1, a + row + 1, a, a + row + 1, a + row]);
        }
    }
    part
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_are_closed_and_face_outwards() {
        let expected = [
            ("Box", 1.0),
            ("Sphere", 0.52),
            ("Cylinder", 0.78),
            ("Cone", 0.26),
            ("Coin", 0.028),
            ("Capsule", 1.31),
            ("Ramp", 0.5),
            ("Floor", 1600.0),
            ("Person", 0.61),
        ];
        let model = model();
        assert_eq!(model.meshes.len(), expected.len());
        for (mesh, (name, volume)) in model.meshes.iter().zip(expected) {
            assert_eq!(mesh.name, name);
            let mut found = 0.0;
            for part in &mesh.parts {
                assert!(part.material < model.materials.len());
                for corners in part.indices.as_chunks::<3>().0 {
                    let [a, b, c] = corners.map(|i| part.vertices[i as usize]);
                    let cross = (b.position - a.position).cross(c.position - a.position);
                    found += a.position.dot(cross) / 6.0;
                    if cross.length() > 1e-5 {
                        let normal = a.normal + b.normal + c.normal;
                        assert!(cross.dot(normal) > 0.0, "{name} is inside out");
                    }
                }
                for vertex in &part.vertices {
                    assert!((vertex.normal.length() - 1.0).abs() < 1e-4, "{name}");
                }
            }
            assert!((found - volume).abs() < 0.02, "{name}: {found}");
        }
    }
}
