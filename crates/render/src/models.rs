use std::{collections::HashMap, sync::Arc};

use bytemuck::{Pod, Zeroable};
use glam::{Vec2, Vec3, Vec4};
use narcoleptic_assets::{Alpha, Assets, Image, Material, Model, Texture};
use wgpu::util::DeviceExt;

use crate::{
    Gpu,
    frustum::Sphere,
    textures::{TextureUploader, create_sampler},
};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MaterialUniform {
    base_color: Vec4,
    emissive: Vec3,
    metallic: f32,
    uv_x: Vec2,
    uv_y: Vec2,
    uv_offset: Vec2,
    roughness: f32,
    normal_scale: f32,
    occlusion_strength: f32,
    alpha_cutoff: f32,
    double_sided: u32,
    has_normal_map: u32,
}

pub struct GpuPart {
    pub vertices: wgpu::Buffer,
    pub indices: wgpu::Buffer,
    pub index_count: u32,
    pub material: usize,
    pub bounds: Sphere,
}

pub struct GpuMaterial {
    pub bind_group: wgpu::BindGroup,
    pub alpha: Alpha,
    pub double_sided: bool,
}

pub struct GpuModel {
    pub parts: Vec<GpuPart>,
    pub materials: Vec<GpuMaterial>,
    meshes: HashMap<String, std::ops::Range<usize>>,
}

#[derive(Default)]
pub struct GpuModels {
    models: Vec<Option<GpuModel>>,
    files: HashMap<String, (Option<Arc<Model>>, Option<usize>)>,
    generation: u64,
}

impl GpuModels {
    pub fn refresh(&mut self, assets: &Assets) {
        if self.generation == assets.generation() {
            return;
        }
        self.generation = assets.generation();
        let models = &mut self.models;
        self.files.retain(|file, (known, index)| {
            let same = match (known, assets.loaded(file)) {
                (Some(known), Some(now)) => Arc::ptr_eq(known, &now),
                _ => false,
            };
            if let (false, Some(index)) = (same, index) {
                models[*index] = None;
            }
            same
        });
    }

    pub fn find(
        &mut self,
        gpu: &Gpu,
        material_layout: &wgpu::BindGroupLayout,
        assets: &Assets,
        file: &str,
        mesh: &str,
    ) -> Option<(usize, std::ops::Range<usize>)> {
        let model = match self.files.get(file) {
            Some((_, known)) => (*known)?,
            None => {
                let loaded = assets.model(file);
                let index = loaded.as_ref().map(|model| {
                    let model = GpuModel::new(gpu, material_layout, model);
                    self.models.push(Some(model));
                    self.models.len() - 1
                });
                self.files.insert(file.to_owned(), (loaded, index));
                index?
            }
        };
        let meshes = &mut self.models[model].as_mut()?.meshes;
        if let Some(parts) = meshes.get(mesh) {
            return Some((model, parts.clone()));
        }
        log::error!("{file} has no mesh called {mesh}");
        meshes.insert(mesh.to_owned(), 0..0);
        None
    }

    pub fn get(&self, model: usize) -> &GpuModel {
        self.models[model]
            .as_ref()
            .expect("models in use are never removed")
    }
}

impl GpuModel {
    fn new(gpu: &Gpu, material_layout: &wgpu::BindGroupLayout, model: &Model) -> Self {
        let buffer = |label, contents: &[u8], usage| {
            gpu.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents,
                    usage,
                })
        };
        let mut parts = Vec::new();
        let mut meshes = HashMap::new();
        for mesh in &model.meshes {
            let first = parts.len();
            parts.extend(mesh.parts.iter().map(|part| {
                let (min, max) = part
                    .vertices
                    .iter()
                    .fold((Vec3::MAX, Vec3::MIN), |(min, max), v| {
                        (min.min(v.position), max.max(v.position))
                    });
                GpuPart {
                    vertices: buffer(
                        "vertices",
                        bytemuck::cast_slice(&part.vertices),
                        wgpu::BufferUsages::VERTEX,
                    ),
                    indices: buffer(
                        "indices",
                        bytemuck::cast_slice(&part.indices),
                        wgpu::BufferUsages::INDEX,
                    ),
                    index_count: part.indices.len() as u32,
                    material: part.material,
                    bounds: Sphere {
                        center: (min + max) * 0.5,
                        radius: (max - min).length() * 0.5,
                    },
                }
            }));
            meshes.insert(mesh.name.clone(), first..parts.len());
        }
        let mut uploader = MaterialUploader::new(gpu, material_layout, model);
        Self {
            parts,
            materials: model
                .materials
                .iter()
                .map(|material| uploader.upload(material))
                .collect(),
            meshes,
        }
    }
}

struct MaterialUploader<'a> {
    gpu: &'a Gpu,
    layout: &'a wgpu::BindGroupLayout,
    model: &'a Model,
    textures: TextureUploader,
    uploaded: HashMap<(usize, bool), wgpu::TextureView>,
    white: wgpu::TextureView,
}

impl<'a> MaterialUploader<'a> {
    fn new(gpu: &'a Gpu, layout: &'a wgpu::BindGroupLayout, model: &'a Model) -> Self {
        let textures = TextureUploader::new(gpu);
        let white = textures.upload(
            gpu,
            &Image {
                width: 1,
                height: 1,
                pixels: vec![255; 4],
            },
            false,
        );
        Self {
            gpu,
            layout,
            model,
            textures,
            uploaded: HashMap::new(),
            white,
        }
    }

    fn view(&mut self, texture: Option<usize>, srgb: bool) -> wgpu::TextureView {
        let Some(texture) = texture else {
            return self.white.clone();
        };
        let image = self.model.textures[texture].image;
        self.uploaded
            .entry((image, srgb))
            .or_insert_with(|| {
                self.textures
                    .upload(self.gpu, &self.model.images[image], srgb)
            })
            .clone()
    }

    fn upload(&mut self, material: &Material) -> GpuMaterial {
        let maps = [
            (material.base_color_texture, true),
            (material.metallic_roughness_texture, false),
            (material.normal_texture, false),
            (material.occlusion_texture, false),
            (material.emissive_texture, true),
        ];
        let sampling = maps
            .iter()
            .find_map(|(texture, _)| *texture)
            .map_or(Texture::default(), |texture| self.model.textures[texture]);
        let sampler = create_sampler(self.gpu, &sampling);
        let views = maps.map(|(texture, srgb)| self.view(texture, srgb));

        let uniform = MaterialUniform {
            base_color: material.base_color,
            emissive: material.emissive,
            metallic: material.metallic,
            uv_x: material.uv_transform.matrix2.x_axis,
            uv_y: material.uv_transform.matrix2.y_axis,
            uv_offset: material.uv_transform.translation,
            roughness: material.roughness,
            normal_scale: material.normal_scale,
            occlusion_strength: material.occlusion_strength,
            alpha_cutoff: match material.alpha {
                Alpha::Mask(cutoff) => cutoff,
                _ => -1.0,
            },
            double_sided: material.double_sided.into(),
            has_normal_map: material.normal_texture.is_some().into(),
        };
        let device = &self.gpu.device;
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("material"),
            contents: bytemuck::bytes_of(&uniform),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let resources = [
            uniform.as_entire_binding(),
            wgpu::BindingResource::Sampler(&sampler),
        ]
        .into_iter()
        .chain(views.iter().map(wgpu::BindingResource::TextureView));
        let entries: Vec<_> = (0..)
            .zip(resources)
            .map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource })
            .collect();
        GpuMaterial {
            bind_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("material"),
                layout: self.layout,
                entries: &entries,
            }),
            alpha: material.alpha,
            double_sided: material.double_sided,
        }
    }
}
