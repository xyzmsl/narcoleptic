use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use glam::{Affine2, Quat, Vec2, Vec3, Vec4};
use gltf::{
    camera::Projection,
    image::Format,
    khr_lights_punctual::Kind,
    material::AlphaMode,
    mesh::Mode,
    texture::{MagFilter, WrappingMode},
};

use crate::{Alpha, Image, Light, Material, Mesh, MeshPart, Model, Node, Texture, Vertex, Wrap};

const FAINTEST_USEFUL_LIGHT: f32 = 5.0;

const EMISSION_TO_NITS: f32 = 683.0;

pub fn load_gltf(path: &Path) -> Result<(Model, Vec<PathBuf>)> {
    let (document, buffers, images) =
        gltf::import(path).with_context(|| format!("could not load {}", path.display()))?;

    let mut materials: Vec<Material> = document.materials().map(convert_material).collect();
    let default_material = materials.len();
    materials.push(Material::default());

    let mut names = UniqueNames::default();
    let meshes = document
        .meshes()
        .map(|mesh| {
            let name = names.claim(mesh.name().unwrap_or("Mesh"));
            let mut parts = Vec::new();
            for primitive in mesh.primitives() {
                let part = convert_primitive(&primitive, &buffers, default_material)
                    .with_context(|| format!("mesh {name} in {}", path.display()))?;
                parts.extend(part);
            }
            Ok(Mesh { name, parts })
        })
        .collect::<Result<_>>()?;

    Ok((
        Model {
            meshes,
            images: images
                .into_iter()
                .map(convert_image)
                .collect::<Result<_>>()?,
            textures: document.textures().map(convert_texture).collect(),
            materials,
            nodes: convert_nodes(&document),
        },
        files_used(path, &document),
    ))
}

fn convert_primitive(
    primitive: &gltf::Primitive,
    buffers: &[gltf::buffer::Data],
    default_material: usize,
) -> Result<Option<MeshPart>> {
    if primitive.mode() != Mode::Triangles {
        log::warn!("skipped part of a mesh made of {:?}", primitive.mode());
        return Ok(None);
    }
    let reader = primitive.reader(|buffer| Some(&buffers[buffer.index()]));
    let positions = reader.read_positions().context("it has no positions")?;
    let mut vertices: Vec<Vertex> = positions
        .map(|position| Vertex {
            position: position.into(),
            normal: Vec3::ZERO,
            uv: Vec2::ZERO,
        })
        .collect();
    if let Some(uvs) = reader.read_tex_coords(0) {
        for (vertex, uv) in vertices.iter_mut().zip(uvs.into_f32()) {
            vertex.uv = uv.into();
        }
    }
    let mut indices: Vec<u32> = match reader.read_indices() {
        Some(indices) => indices.into_u32().collect(),
        None => (0..vertices.len() as u32).collect(),
    };
    ensure!(
        indices.iter().all(|&i| (i as usize) < vertices.len()),
        "it refers to vertices it doesn't have"
    );
    indices.truncate(indices.len() / 3 * 3);
    match reader.read_normals() {
        Some(normals) => {
            for (vertex, normal) in vertices.iter_mut().zip(normals) {
                vertex.normal = normal.into();
            }
        }
        None => (vertices, indices) = flat_shaded(&vertices, &indices),
    }
    Ok((!indices.is_empty()).then(|| MeshPart {
        vertices,
        indices,
        material: primitive.material().index().unwrap_or(default_material),
    }))
}

fn convert_nodes(document: &gltf::Document) -> Vec<Node> {
    let Some(scene) = document
        .default_scene()
        .or_else(|| document.scenes().next())
    else {
        return Vec::new();
    };
    let mut nodes = Vec::new();
    let mut pending: Vec<(gltf::Node, Option<usize>)> =
        scene.nodes().map(|node| (node, None)).collect();
    pending.reverse();
    while let Some((node, parent)) = pending.pop() {
        let children: Vec<_> = node
            .children()
            .map(|child| (child, Some(nodes.len())))
            .collect();
        pending.extend(children.into_iter().rev());

        let (translation, rotation, scale) = node.transform().decomposed();
        nodes.push(Node {
            name: node.name().unwrap_or("Node").to_owned(),
            parent,
            translation: translation.into(),
            rotation: Quat::from_array(rotation).normalize(),
            scale: scale.into(),
            mesh: node.mesh().map(|mesh| mesh.index()),
            light: node.light().and_then(|light| convert_light(&light)),
            camera_fov_y: node.camera().and_then(|camera| match camera.projection() {
                Projection::Perspective(lens) => Some(lens.yfov()),
                Projection::Orthographic(_) => None,
            }),
        });
    }
    nodes
}

fn convert_light(light: &gltf::khr_lights_punctual::Light) -> Option<Light> {
    let color = Vec3::from(light.color());
    match light.kind() {
        Kind::Directional => Some(Light::Sun {
            color,
            lux: light.intensity(),
        }),
        Kind::Point => {
            let brightest = color.max_element() * light.intensity();
            Some(Light::Point {
                color,
                candela: light.intensity(),
                range: light
                    .range()
                    .unwrap_or_else(|| (brightest / FAINTEST_USEFUL_LIGHT).sqrt()),
            })
        }
        Kind::Spot { .. } => {
            log::warn!("spot lights are not supported yet");
            None
        }
    }
}

fn files_used(path: &Path, document: &gltf::Document) -> Vec<PathBuf> {
    let folder = path.parent().unwrap_or(Path::new(""));
    let buffers = document
        .buffers()
        .filter_map(|buffer| match buffer.source() {
            gltf::buffer::Source::Uri(uri) => Some(uri),
            gltf::buffer::Source::Bin => None,
        });
    let images = document.images().filter_map(|image| match image.source() {
        gltf::image::Source::Uri { uri, .. } => Some(uri),
        gltf::image::Source::View { .. } => None,
    });
    let separate = buffers
        .chain(images)
        .filter(|uri| !uri.starts_with("data:"))
        .map(|uri| match urlencoding::decode(uri) {
            Ok(decoded) => folder.join(&*decoded),
            Err(_) => folder.join(uri),
        });
    std::iter::once(path.to_owned()).chain(separate).collect()
}

#[derive(Default)]
struct UniqueNames {
    used: HashSet<String>,
    counts: HashMap<String, usize>,
}

impl UniqueNames {
    fn claim(&mut self, name: &str) -> String {
        let mut unique = name.to_owned();
        while !self.used.insert(unique.clone()) {
            let count = self.counts.entry(name.to_owned()).or_insert(1);
            *count += 1;
            unique = format!("{name} ({count})");
        }
        unique
    }
}

fn flat_shaded(vertices: &[Vertex], indices: &[u32]) -> (Vec<Vertex>, Vec<u32>) {
    let mut flat = Vec::with_capacity(indices.len());
    for triangle in indices.as_chunks::<3>().0 {
        let [a, b, c] = triangle.map(|i| vertices[i as usize]);
        let normal = (b.position - a.position)
            .cross(c.position - a.position)
            .normalize_or_zero();
        flat.extend([a, b, c].map(|vertex| Vertex { normal, ..vertex }));
    }
    let indices = (0..flat.len() as u32).collect();
    (flat, indices)
}

fn convert_image(image: gltf::image::Data) -> Result<Image> {
    let gltf::image::Data {
        pixels,
        format,
        width,
        height,
    } = image;
    let rgba: Vec<u8> = match format {
        Format::R8G8B8A8 => pixels,
        Format::R8G8B8 => expand(&pixels, 3, |p| [p[0], p[1], p[2], 255]),
        Format::R8G8 => expand(&pixels, 2, |p| [p[0], p[0], p[0], p[1]]),
        Format::R8 => expand(&pixels, 1, |p| [p[0], p[0], p[0], 255]),
        Format::R16 => expand(&pixels, 2, |p| [p[1], p[1], p[1], 255]),
        Format::R16G16 => expand(&pixels, 4, |p| [p[1], p[1], p[1], p[3]]),
        Format::R16G16B16 => expand(&pixels, 6, |p| [p[1], p[3], p[5], 255]),
        Format::R16G16B16A16 => expand(&pixels, 8, |p| [p[1], p[3], p[5], p[7]]),
        Format::R32G32B32FLOAT | Format::R32G32B32A32FLOAT => {
            anyhow::bail!("floating-point textures are not supported")
        }
    };
    Ok(Image {
        width,
        height,
        pixels: rgba,
    })
}

fn expand(pixels: &[u8], stride: usize, to_rgba: impl Fn(&[u8]) -> [u8; 4]) -> Vec<u8> {
    pixels.chunks_exact(stride).flat_map(to_rgba).collect()
}

fn convert_texture(texture: gltf::Texture) -> Texture {
    let wrap = |mode| match mode {
        WrappingMode::Repeat => Wrap::Repeat,
        WrappingMode::MirroredRepeat => Wrap::Mirror,
        WrappingMode::ClampToEdge => Wrap::Clamp,
    };
    let sampler = texture.sampler();
    Texture {
        image: texture.source().index(),
        wrap_u: wrap(sampler.wrap_s()),
        wrap_v: wrap(sampler.wrap_t()),
        pixelated: sampler.mag_filter() == Some(MagFilter::Nearest),
    }
}

fn convert_material(material: gltf::Material) -> Material {
    let pbr = material.pbr_metallic_roughness();
    let base = pbr.base_color_texture();
    let metallic_roughness = pbr.metallic_roughness_texture();
    let emissive = material.emissive_texture();
    let uv_transform = [&base, &metallic_roughness, &emissive]
        .into_iter()
        .flatten()
        .find_map(|info| info.texture_transform())
        .map_or(Affine2::IDENTITY, |t| {
            Affine2::from_scale_angle_translation(
                t.scale().into(),
                -t.rotation(),
                t.offset().into(),
            )
        });
    Material {
        base_color: Vec4::from(pbr.base_color_factor()),
        metallic: pbr.metallic_factor(),
        roughness: pbr.roughness_factor(),
        emissive: Vec3::from(material.emissive_factor())
            * material.emissive_strength().unwrap_or(1.0)
            * EMISSION_TO_NITS,
        normal_scale: material.normal_texture().map_or(1.0, |t| t.scale()),
        occlusion_strength: material.occlusion_texture().map_or(1.0, |t| t.strength()),
        alpha: match material.alpha_mode() {
            AlphaMode::Opaque => Alpha::Opaque,
            AlphaMode::Mask => Alpha::Mask(material.alpha_cutoff().unwrap_or(0.5)),
            AlphaMode::Blend => Alpha::Blend,
        },
        double_sided: material.double_sided(),
        uv_transform,
        base_color_texture: base.map(|t| t.texture().index()),
        metallic_roughness_texture: metallic_roughness.map(|t| t.texture().index()),
        normal_texture: material.normal_texture().map(|t| t.texture().index()),
        occlusion_texture: material.occlusion_texture().map(|t| t.texture().index()),
        emissive_texture: emissive.map(|t| t.texture().index()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_names_are_numbered() {
        let mut names = UniqueNames::default();
        let claimed = ["A", "A (2)", "A", "B", "A"].map(|name| names.claim(name));
        assert_eq!(claimed, ["A", "A (2)", "A (3)", "B", "A (4)"]);
    }
}
