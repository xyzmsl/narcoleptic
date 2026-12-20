use std::{num::NonZeroU64, ops::Range};

use bytemuck::{Pod, Zeroable};
use glam::{Affine3A, Mat4, Vec3, Vec4};
use narcoleptic_assets::{Alpha, Assets, Vertex};
use narcoleptic_ecs::{Without, World};
use narcoleptic_scene::{Environment, GlobalTransform, Hidden, MeshRenderer, PointLight, Sun};

use crate::{
    Camera, Gpu,
    frustum::{Frustum, Sphere},
    models::{GpuMaterial, GpuModels, GpuPart},
    shadows::{
        CASCADES, Cascade, POINT_MAP_SIZE, POINT_NEAR, POINT_SHADOWS, SUN_MAP_SIZE, point_faces,
        sun_cascades,
    },
    timer::{GpuTimer, GpuTimes},
};

const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;
const MAX_POINT_LIGHTS: usize = 256;
const SHADOW_VIEWS: usize = CASCADES + POINT_SHADOWS * 6;
const SHADOW_VIEW_STRIDE: u64 = 256;

#[derive(Debug, Clone, Copy)]
pub struct Frame {
    pub camera: Camera,
    pub exposure: f32,
    pub sun_shadows: bool,
    pub point_shadows: bool,
    pub alpha: f32,
    pub area: Option<Area>,
    pub grid: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Area {
    pub(crate) fn inside(self, width: u32, height: u32) -> Self {
        let (x, y) = (self.x.min(width - 1), self.y.min(height - 1));
        Self {
            x,
            y,
            width: self.width.clamp(1, width - x),
            height: self.height.clamp(1, height - y),
        }
    }
}

impl Frame {
    pub fn new(camera: Camera) -> Self {
        Self {
            camera,
            exposure: 1.0 / 683.0,
            sun_shadows: true,
            point_shadows: true,
            alpha: 1.0,
            area: None,
            grid: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct DrawStats {
    pub objects: u32,
    pub visible_objects: u32,
    pub visible_triangles: u32,
    pub draw_calls: u32,
    pub gpu: GpuTimes,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: Mat4,
    camera_position: Vec3,
    exposure: f32,
    camera_forward: Vec3,
    point_light_count: u32,
    camera_right: Vec3,
    sun_shadows: u32,
    camera_up: Vec3,
    point_shadow_near: f32,
    sun_direction: Vec4,
    sun_color: Vec4,
    zenith: Vec4,
    horizon: Vec4,
    ground: Vec4,
    cascade_ends: Vec4,
    cascade_texels: Vec4,
    cascades: [Mat4; CASCADES],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PointLightData {
    position: Vec3,
    range: f32,
    color: Vec3,
    shadow: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct InstanceData {
    model: Mat4,
    normal: [Vec4; 3],
}

struct Object {
    kind: Kind,
    bounds: Sphere,
    instance: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Kind {
    model: usize,
    part: usize,
    mirrored: bool,
}

struct Batch {
    kind: Kind,
    range: Range<u32>,
}

#[derive(Default)]
struct Batches {
    instances: Vec<u32>,
}

impl Batches {
    fn add<'a>(&mut self, objects: impl IntoIterator<Item = &'a Object>) -> Vec<Batch> {
        let mut batches: Vec<Batch> = Vec::new();
        for object in objects {
            let position = self.instances.len() as u32;
            self.instances.push(object.instance);
            match batches.last_mut() {
                Some(batch) if batch.kind == object.kind => batch.range.end += 1,
                _ => batches.push(Batch {
                    kind: object.kind,
                    range: position..position + 1,
                }),
            }
        }
        batches
    }
}

struct ShadowView {
    slot: usize,
    batches: Vec<Batch>,
}

struct WorldView {
    opaque: Vec<Batch>,
    blended: Vec<Batch>,
}

#[derive(Default)]
struct Visible {
    objects: Vec<Object>,
    instances: Vec<InstanceData>,
    sun: Option<(Vec3, Vec3)>,
    environment: Environment,
    point_lights: Vec<PointLightData>,
}

struct MeshPipelines {
    skip_back: wgpu::RenderPipeline,
    skip_front: wgpu::RenderPipeline,
    draw_both: wgpu::RenderPipeline,
}

struct Targets {
    color: wgpu::TextureView,
    resolved: wgpu::TextureView,
    depth: wgpu::TextureView,
    tonemap_bind_group: wgpu::BindGroup,
}

struct Instances {
    buffer: wgpu::Buffer,
    frame_bind_group: wgpu::BindGroup,
    shadow_bind_group: wgpu::BindGroup,
}

pub struct Renderer {
    models: GpuModels,
    material_layout: wgpu::BindGroupLayout,
    size: (u32, u32),
    targets: Targets,
    globals: wgpu::Buffer,
    point_lights: wgpu::Buffer,
    shadow_views: wgpu::Buffer,
    frame_layout: wgpu::BindGroupLayout,
    shadow_layout: wgpu::BindGroupLayout,
    sun_map: wgpu::TextureView,
    point_maps: wgpu::TextureView,
    shadow_sampler: wgpu::Sampler,
    instances: Option<Instances>,
    draw_order: wgpu::Buffer,
    shadow_targets: Vec<wgpu::TextureView>,
    shadow_contents: [Option<u64>; SHADOW_VIEWS],
    opaque: MeshPipelines,
    masked: MeshPipelines,
    blended: MeshPipelines,
    shadow_opaque: wgpu::RenderPipeline,
    shadow_masked: wgpu::RenderPipeline,
    sky: wgpu::RenderPipeline,
    grid: wgpu::RenderPipeline,
    tonemap: wgpu::RenderPipeline,
    timer: Option<GpuTimer>,
}

impl Renderer {
    pub fn new(gpu: &Gpu, output: wgpu::TextureFormat, size: (u32, u32)) -> Self {
        let device = &gpu.device;
        let material_layout = material_layout(device);
        let buffer = |label, size, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let globals = buffer(
            "globals",
            size_of::<Globals>() as u64,
            wgpu::BufferUsages::UNIFORM,
        );
        let point_lights = buffer(
            "point lights",
            (size_of::<PointLightData>() * MAX_POINT_LIGHTS) as u64,
            wgpu::BufferUsages::STORAGE,
        );
        let shadow_views = buffer(
            "shadow views",
            SHADOW_VIEW_STRIDE * SHADOW_VIEWS as u64,
            wgpu::BufferUsages::UNIFORM,
        );

        let sun_map = shadow_map(device, "sun shadows", SUN_MAP_SIZE, CASCADES);
        let point_map = shadow_map(device, "point shadows", POINT_MAP_SIZE, POINT_SHADOWS * 6);
        let layers = |texture: &wgpu::Texture| -> Vec<wgpu::TextureView> {
            (0..texture.depth_or_array_layers())
                .map(|layer| {
                    texture.create_view(&wgpu::TextureViewDescriptor {
                        dimension: Some(wgpu::TextureViewDimension::D2),
                        base_array_layer: layer,
                        array_layer_count: Some(1),
                        ..Default::default()
                    })
                })
                .collect()
        };
        let shadow_targets = [layers(&sun_map), layers(&point_map)].concat();
        let whole = |texture: &wgpu::Texture, dimension| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(dimension),
                ..Default::default()
            })
        };
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadows"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::GreaterEqual),
            ..Default::default()
        });

        let frame_layout = frame_layout(device);
        let shadow_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow"),
            entries: &[
                layout_entry(
                    0,
                    wgpu::ShaderStages::VERTEX,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: None,
                    },
                ),
                layout_entry(1, wgpu::ShaderStages::VERTEX, storage_binding()),
            ],
        });
        let pipelines = PipelineFactory::new(
            device,
            output,
            &frame_layout,
            &material_layout,
            &shadow_layout,
        );
        let tonemap = pipelines.tonemap();
        Self {
            models: GpuModels::default(),
            size,
            targets: Targets::new(device, size, &tonemap),
            globals,
            point_lights,
            shadow_views,
            sun_map: whole(&sun_map, wgpu::TextureViewDimension::D2Array),
            point_maps: whole(&point_map, wgpu::TextureViewDimension::CubeArray),
            shadow_sampler,
            instances: None,
            draw_order: draw_order(device, 1024),
            shadow_targets,
            shadow_contents: [None; SHADOW_VIEWS],
            opaque: pipelines.mesh("fs_opaque", false),
            masked: pipelines.mesh("fs_masked", false),
            blended: pipelines.mesh("fs_opaque", true),
            shadow_opaque: pipelines.shadow(false),
            shadow_masked: pipelines.shadow(true),
            sky: pipelines.sky(),
            grid: pipelines.grid(),
            tonemap,
            material_layout,
            frame_layout,
            shadow_layout,
            timer: GpuTimer::new(gpu),
        }
    }

    pub fn fit(&mut self, gpu: &Gpu, frame: &Frame, (width, height): (u32, u32)) -> Frame {
        let area = frame.area.map(|area| area.inside(width, height));
        let size = area.map_or((width, height), |area| (area.width, area.height));
        if size != self.size {
            self.targets = Targets::new(&gpu.device, size, &self.tonemap);
            self.size = size;
        }
        Frame { area, ..*frame }
    }

    pub fn draw(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        assets: &Assets,
        world: &World,
        frame: &Frame,
    ) -> DrawStats {
        let visible = self.collect(gpu, assets, world, frame);
        let mut stats = DrawStats {
            objects: visible.objects.len() as u32,
            gpu: self
                .timer
                .as_mut()
                .map(GpuTimer::latest)
                .unwrap_or_default(),
            ..Default::default()
        };
        let aspect = self.size.0 as f32 / self.size.1 as f32;
        let cascades = visible
            .sun
            .filter(|_| frame.sun_shadows)
            .map(|(direction, _)| {
                sun_cascades(&frame.camera, aspect, direction, bounds(&visible.objects))
            });

        let mut batches = Batches::default();
        let shadow_views = self.plan_shadows(gpu, cascades.as_ref(), &visible, &mut batches);
        let world_view = self.plan_world(&frame.camera, aspect, &visible.objects, &mut batches);

        let instances = self.upload_instances(gpu, &visible.instances);
        self.upload_draw_order(gpu, &batches.instances);
        self.upload_globals(gpu, frame, aspect, cascades.as_ref(), &visible);
        self.mark(encoder, 0);
        self.draw_shadows(encoder, &instances, &shadow_views, &mut stats);
        self.mark(encoder, 1);
        self.draw_world(encoder, &instances, &world_view, frame.grid, &mut stats);
        self.instances = Some(instances);
        self.mark(encoder, 2);

        let mut pass = color_pass(encoder, "tonemap", target);
        if let Some(area) = frame.area {
            let [x, y, width, height] =
                [area.x, area.y, area.width, area.height].map(|length| length as f32);
            pass.set_viewport(x, y, width, height, 0.0, 1.0);
        }
        pass.set_pipeline(&self.tonemap);
        pass.set_bind_group(0, &self.targets.tonemap_bind_group, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        self.mark(encoder, 3);
        if let Some(timer) = &mut self.timer {
            timer.finish(encoder);
        }
        stats
    }

    pub fn submitted(&mut self) {
        if let Some(timer) = &mut self.timer {
            timer.submitted();
        }
    }

    fn mark(&self, encoder: &mut wgpu::CommandEncoder, moment: u32) {
        if let Some(timer) = &self.timer {
            timer.mark(encoder, moment);
        }
    }

    fn collect(&mut self, gpu: &Gpu, assets: &Assets, world: &World, frame: &Frame) -> Visible {
        self.models.refresh(assets);
        let mut visible = Visible::default();
        world.each::<(&MeshRenderer, &GlobalTransform, Without<Hidden>)>(
            |_, (renderer, transform, ())| {
                let found = self.models.find(
                    gpu,
                    &self.material_layout,
                    assets,
                    &renderer.file,
                    &renderer.mesh,
                );
                let Some((model, parts)) = found else { return };
                let transform = transform.at(frame.alpha);
                let axes = transform.matrix3;
                let scale = axes
                    .x_axis
                    .length()
                    .max(axes.y_axis.length())
                    .max(axes.z_axis.length());
                let instance = visible.instances.len() as u32;
                visible.instances.push(InstanceData::new(&transform));
                for part in parts {
                    let local = self.models.get(model).parts[part].bounds;
                    visible.objects.push(Object {
                        kind: Kind {
                            model,
                            part,
                            mirrored: axes.determinant() < 0.0,
                        },
                        bounds: Sphere {
                            center: transform.transform_point3(local.center),
                            radius: local.radius * scale,
                        },
                        instance,
                    });
                }
            },
        );
        visible.objects.sort_by_key(|object| object.kind);
        world.each::<(&Sun, &GlobalTransform)>(|_, (sun, transform)| {
            let direction = transform.at(frame.alpha).transform_vector3(Vec3::NEG_Z);
            visible
                .sun
                .get_or_insert((direction.normalize_or(Vec3::NEG_Y), sun.color * sun.lux));
        });
        let mut environment = None;
        world.each::<&Environment>(|_, found| {
            environment.get_or_insert(*found);
        });
        visible.environment = environment.unwrap_or_default();
        visible.point_lights = point_lights(world, frame);
        visible
    }

    fn upload_instances(&mut self, gpu: &Gpu, data: &[InstanceData]) -> Instances {
        let bytes: &[u8] = bytemuck::cast_slice(data);
        let instances = self
            .instances
            .take()
            .filter(|instances| instances.buffer.size() >= bytes.len() as u64)
            .unwrap_or_else(|| {
                let count = data.len().next_power_of_two().max(64);
                self.create_instances(gpu, (count * size_of::<InstanceData>()) as u64)
            });
        gpu.queue.write_buffer(&instances.buffer, 0, bytes);
        instances
    }

    fn upload_draw_order(&mut self, gpu: &Gpu, instances: &[u32]) {
        let bytes: &[u8] = bytemuck::cast_slice(instances);
        if self.draw_order.size() < bytes.len() as u64 {
            self.draw_order = draw_order(&gpu.device, instances.len().next_power_of_two());
        }
        gpu.queue.write_buffer(&self.draw_order, 0, bytes);
    }

    fn create_instances(&self, gpu: &Gpu, size: u64) -> Instances {
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("instances"),
            size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let frame_bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("frame"),
            layout: &self.frame_layout,
            entries: &[
                entry(0, self.globals.as_entire_binding()),
                entry(1, self.point_lights.as_entire_binding()),
                entry(2, wgpu::BindingResource::TextureView(&self.sun_map)),
                entry(3, wgpu::BindingResource::TextureView(&self.point_maps)),
                entry(4, wgpu::BindingResource::Sampler(&self.shadow_sampler)),
                entry(5, buffer.as_entire_binding()),
            ],
        });
        let shadow_bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow"),
            layout: &self.shadow_layout,
            entries: &[
                entry(
                    0,
                    wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &self.shadow_views,
                        offset: 0,
                        size: NonZeroU64::new(size_of::<Mat4>() as u64),
                    }),
                ),
                entry(1, buffer.as_entire_binding()),
            ],
        });
        Instances {
            buffer,
            frame_bind_group,
            shadow_bind_group,
        }
    }

    fn part(&self, kind: Kind) -> (&GpuPart, &GpuMaterial) {
        let model = self.models.get(kind.model);
        let part = &model.parts[kind.part];
        (part, &model.materials[part.material])
    }

    fn upload_globals(
        &self,
        gpu: &Gpu,
        frame: &Frame,
        aspect: f32,
        cascades: Option<&[Cascade; CASCADES]>,
        visible: &Visible,
    ) {
        let camera = &frame.camera;
        let Visible {
            environment,
            point_lights,
            ..
        } = visible;
        let (sun_direction, sun_color) = visible.sun.unwrap_or((Vec3::NEG_Y, Vec3::ZERO));
        let (right, up) = camera.axes();
        let half = camera.half_extent(aspect);
        let per_cascade = |value: fn(&Cascade) -> f32| {
            Vec4::from(cascades.map_or([0.0; 4], |c| c.each_ref().map(value)))
        };
        let globals = Globals {
            view_proj: camera.view_proj(aspect),
            camera_position: camera.position,
            exposure: frame.exposure,
            camera_forward: camera.direction,
            point_light_count: point_lights.len() as u32,
            camera_right: right * half.x,
            sun_shadows: cascades.is_some().into(),
            camera_up: up * half.y,
            point_shadow_near: POINT_NEAR,
            sun_direction: sun_direction.extend(0.0),
            sun_color: sun_color.extend(0.0),
            zenith: environment.zenith.extend(0.0),
            horizon: environment.horizon.extend(0.0),
            ground: environment.ground.extend(0.0),
            cascade_ends: per_cascade(|c| c.end),
            cascade_texels: per_cascade(|c| c.texel),
            cascades: cascades.map_or([Mat4::IDENTITY; 4], |c| c.each_ref().map(|c| c.view_proj)),
        };
        gpu.queue
            .write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));
        gpu.queue
            .write_buffer(&self.point_lights, 0, bytemuck::cast_slice(point_lights));
    }

    fn plan_shadows(
        &mut self,
        gpu: &Gpu,
        cascades: Option<&[Cascade; CASCADES]>,
        visible: &Visible,
        batches: &mut Batches,
    ) -> Vec<ShadowView> {
        let sun_views = cascades
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(i, cascade)| (i, cascade.view_proj, None));
        let point_views = visible
            .point_lights
            .iter()
            .filter(|light| light.shadow >= 0)
            .flat_map(|light| {
                let first = CASCADES + light.shadow as usize * 6;
                point_faces(light.position)
                    .into_iter()
                    .enumerate()
                    .map(move |(face, view)| (first + face, view, Some(light)))
            });
        let fingerprints: Vec<u64> = visible
            .instances
            .iter()
            .map(|instance| fingerprint(0, bytemuck::bytes_of(&instance.model)))
            .collect();

        let mut changed = Vec::new();
        for (slot, view_proj, light) in sun_views.chain(point_views) {
            let frustum = Frustum::new(&view_proj);
            let casters: Vec<&Object> = visible
                .objects
                .iter()
                .filter(|object| {
                    let bounds = &object.bounds;
                    light.is_none_or(|light| {
                        light.position.distance(bounds.center) < light.range + bounds.radius
                    }) && frustum.sees(bounds)
                        && self.part(object.kind).1.alpha != Alpha::Blend
                })
                .collect();
            let mut contents = fingerprint(0, bytemuck::bytes_of(&view_proj));
            for object in &casters {
                let Kind { model, part, .. } = object.kind;
                let placed = fingerprints[object.instance as usize];
                let caster = [model as u64, part as u64, placed];
                contents = fingerprint(contents, bytemuck::bytes_of(&caster));
            }
            if self.shadow_contents[slot].replace(contents) == Some(contents) {
                continue;
            }
            let offset = slot as u64 * SHADOW_VIEW_STRIDE;
            gpu.queue
                .write_buffer(&self.shadow_views, offset, bytemuck::bytes_of(&view_proj));
            changed.push(ShadowView {
                slot,
                batches: batches.add(casters),
            });
        }
        changed
    }

    fn plan_world(
        &self,
        camera: &Camera,
        aspect: f32,
        objects: &[Object],
        batches: &mut Batches,
    ) -> WorldView {
        let frustum = Frustum::new(&camera.view_proj(aspect));
        let alpha = |object: &Object| self.part(object.kind).1.alpha;
        let (mut blended, mut opaque): (Vec<_>, Vec<_>) = objects
            .iter()
            .filter(|object| frustum.sees(&object.bounds))
            .map(|object| {
                (
                    object.bounds.center.distance_squared(camera.position),
                    object,
                )
            })
            .partition(|(_, object)| alpha(object) == Alpha::Blend);
        let mut groups: Vec<&mut [(f32, &Object)]> = opaque
            .chunk_by_mut(|(_, a), (_, b)| a.kind == b.kind)
            .collect();
        for group in &mut groups {
            group.sort_by(|(a, _), (b, _)| a.total_cmp(b));
        }
        groups.sort_by(|a, b| {
            let cutout = |group: &[(f32, &Object)]| alpha(group[0].1) != Alpha::Opaque;
            let nearest = a[0].0.total_cmp(&b[0].0);
            cutout(a).cmp(&cutout(b)).then(nearest)
        });
        blended.sort_by(|(a, _), (b, _)| b.total_cmp(a));
        WorldView {
            opaque: batches.add(
                groups
                    .iter()
                    .flat_map(|group| group.iter().map(|(_, o)| *o)),
            ),
            blended: batches.add(blended.iter().map(|(_, object)| *object)),
        }
    }

    fn draw_shadows(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        instances: &Instances,
        views: &[ShadowView],
        stats: &mut DrawStats,
    ) {
        for view in views {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow"),
                depth_stencil_attachment: Some(depth_attachment(
                    &self.shadow_targets[view.slot],
                    wgpu::StoreOp::Store,
                )),
                ..Default::default()
            });
            let offset = view.slot as u32 * SHADOW_VIEW_STRIDE as u32;
            pass.set_bind_group(0, &instances.shadow_bind_group, &[offset]);
            pass.set_vertex_buffer(1, self.draw_order.slice(..));
            for batch in &view.batches {
                let (part, material) = self.part(batch.kind);
                if matches!(material.alpha, Alpha::Mask(_)) {
                    pass.set_pipeline(&self.shadow_masked);
                    pass.set_bind_group(1, &material.bind_group, &[]);
                } else {
                    pass.set_pipeline(&self.shadow_opaque);
                }
                draw_batch(&mut pass, batch, part, stats);
            }
        }
    }

    fn draw_world(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        instances: &Instances,
        view: &WorldView,
        grid: bool,
        stats: &mut DrawStats,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("world"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.targets.color,
                depth_slice: None,
                resolve_target: Some(&self.targets.resolved),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: Some(depth_attachment(
                &self.targets.depth,
                wgpu::StoreOp::Discard,
            )),
            ..Default::default()
        });
        pass.set_bind_group(0, &instances.frame_bind_group, &[]);
        pass.set_vertex_buffer(1, self.draw_order.slice(..));
        let mut draw = |pass: &mut wgpu::RenderPass, batches: &[Batch]| {
            for batch in batches {
                let (part, material) = self.part(batch.kind);
                let pipelines = match material.alpha {
                    Alpha::Opaque => &self.opaque,
                    Alpha::Mask(_) => &self.masked,
                    Alpha::Blend => &self.blended,
                };
                pass.set_pipeline(match (material.double_sided, batch.kind.mirrored) {
                    (true, _) => &pipelines.draw_both,
                    (false, false) => &pipelines.skip_back,
                    (false, true) => &pipelines.skip_front,
                });
                pass.set_bind_group(1, &material.bind_group, &[]);
                draw_batch(pass, batch, part, stats);
                stats.visible_objects += batch.range.len() as u32;
                stats.visible_triangles += batch.range.len() as u32 * part.index_count / 3;
            }
        };
        draw(&mut pass, &view.opaque);
        pass.set_pipeline(&self.sky);
        pass.draw(0..3, 0..1);
        if grid {
            pass.set_pipeline(&self.grid);
            pass.draw(0..3, 0..1);
        }
        draw(&mut pass, &view.blended);
    }
}

impl InstanceData {
    fn new(transform: &Affine3A) -> Self {
        let normal = transform.matrix3.inverse().transpose();
        Self {
            model: Mat4::from(*transform),
            normal: [normal.x_axis, normal.y_axis, normal.z_axis].map(|axis| axis.extend(0.0)),
        }
    }
}

fn draw_batch(pass: &mut wgpu::RenderPass, batch: &Batch, part: &GpuPart, stats: &mut DrawStats) {
    pass.set_vertex_buffer(0, part.vertices.slice(..));
    pass.set_index_buffer(part.indices.slice(..), wgpu::IndexFormat::Uint32);
    pass.draw_indexed(0..part.index_count, 0, batch.range.clone());
    stats.draw_calls += 1;
}

fn fingerprint(start: u64, bytes: &[u8]) -> u64 {
    let (words, _) = bytes.as_chunks();
    words.iter().fold(start, |hash, word| {
        let mixed =
            (hash.rotate_left(23) ^ u64::from_le_bytes(*word)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        mixed ^ (mixed >> 32)
    })
}

fn draw_order(device: &wgpu::Device, count: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("draw order"),
        size: (count * size_of::<u32>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn bounds(objects: &[Object]) -> (Vec3, Vec3) {
    objects
        .iter()
        .map(|object| (object.bounds.center, Vec3::splat(object.bounds.radius)))
        .map(|(center, radius)| (center - radius, center + radius))
        .reduce(|(min, max), (a, b)| (min.min(a), max.max(b)))
        .unwrap_or_default()
}

fn point_lights(world: &World, frame: &Frame) -> Vec<PointLightData> {
    let mut lights = Vec::new();
    world.each::<(&PointLight, &GlobalTransform)>(|_, (light, transform)| {
        let position = transform.at(frame.alpha).translation.into();
        let distance = frame.camera.position.distance_squared(position);
        let color = light.color * light.candela;
        let brightness = color.max_element() / distance.max(1.0);
        let light = PointLightData {
            position,
            range: light.range,
            color,
            shadow: -1,
        };
        lights.push((brightness, light));
    });
    lights.sort_by(|(a, _), (b, _)| b.total_cmp(a));
    let mut lights: Vec<_> = lights
        .into_iter()
        .take(MAX_POINT_LIGHTS)
        .map(|(_, light)| light)
        .collect();
    if frame.point_shadows {
        for (slot, light) in (0..).zip(lights.iter_mut().take(POINT_SHADOWS)) {
            light.shadow = slot;
        }
    }
    lights
}

impl Targets {
    fn new(
        device: &wgpu::Device,
        (width, height): (u32, u32),
        tonemap: &wgpu::RenderPipeline,
    ) -> Self {
        let create = |label, format, sample_count, usage| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: usage | wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let none = wgpu::TextureUsages::empty();
        let resolved = create(
            "resolved color",
            HDR_FORMAT,
            1,
            wgpu::TextureUsages::TEXTURE_BINDING,
        );
        Self {
            color: create("color", HDR_FORMAT, SAMPLES, none),
            depth: create("depth", DEPTH_FORMAT, SAMPLES, none),
            tonemap_bind_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("tonemap"),
                layout: &tonemap.get_bind_group_layout(0),
                entries: &[entry(0, wgpu::BindingResource::TextureView(&resolved))],
            }),
            resolved,
        }
    }
}

struct PipelineFactory<'a> {
    device: &'a wgpu::Device,
    output: wgpu::TextureFormat,
    mesh_layout: wgpu::PipelineLayout,
    sky_layout: wgpu::PipelineLayout,
    shadow_opaque_layout: wgpu::PipelineLayout,
    shadow_masked_layout: wgpu::PipelineLayout,
}

impl<'a> PipelineFactory<'a> {
    fn new(
        device: &'a wgpu::Device,
        output: wgpu::TextureFormat,
        frame: &wgpu::BindGroupLayout,
        material: &wgpu::BindGroupLayout,
        shadow: &wgpu::BindGroupLayout,
    ) -> Self {
        let layout = |groups: &[Option<&wgpu::BindGroupLayout>]| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: groups,
                immediate_size: 0,
            })
        };
        Self {
            device,
            output,
            mesh_layout: layout(&[Some(frame), Some(material)]),
            sky_layout: layout(&[Some(frame)]),
            shadow_opaque_layout: layout(&[Some(shadow)]),
            shadow_masked_layout: layout(&[Some(shadow), Some(material)]),
        }
    }

    fn shader(&self, label: &str, source: &'static str) -> wgpu::ShaderModule {
        self.device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            })
    }

    fn mesh(&self, fragment: &str, blend: bool) -> MeshPipelines {
        let shader = self.shader(
            "mesh",
            concat!(
                include_str!("shaders/frame.wgsl"),
                include_str!("shaders/instances.wgsl"),
                include_str!("shaders/material.wgsl"),
                include_str!("shaders/mesh.wgsl"),
            ),
        );
        let create = |cull_mode| {
            self.device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("mesh"),
                    layout: Some(&self.mesh_layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs_main"),
                        compilation_options: Default::default(),
                        buffers: &[Some(VERTEX_LAYOUT), Some(DRAW_ORDER_LAYOUT)],
                    },
                    primitive: wgpu::PrimitiveState {
                        cull_mode,
                        ..Default::default()
                    },
                    depth_stencil: Some(depth_state(!blend, Default::default())),
                    multisample: multisample(),
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some(fragment),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: HDR_FORMAT,
                            blend: blend.then_some(wgpu::BlendState::ALPHA_BLENDING),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
        };
        MeshPipelines {
            skip_back: create(Some(wgpu::Face::Back)),
            skip_front: create(Some(wgpu::Face::Front)),
            draw_both: create(None),
        }
    }

    fn shadow(&self, masked: bool) -> wgpu::RenderPipeline {
        let shader = self.shader(
            "shadow",
            concat!(
                include_str!("shaders/instances.wgsl"),
                include_str!("shaders/material.wgsl"),
                include_str!("shaders/shadow.wgsl"),
            ),
        );
        let (layout, vertex) = if masked {
            (&self.shadow_masked_layout, "vs_masked")
        } else {
            (&self.shadow_opaque_layout, "vs_opaque")
        };
        let bias = wgpu::DepthBiasState {
            constant: -2,
            slope_scale: -2.0,
            clamp: 0.0,
        };
        self.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("shadow"),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: &[Some(VERTEX_LAYOUT), Some(DRAW_ORDER_LAYOUT)],
                },
                primitive: Default::default(),
                depth_stencil: Some(depth_state(true, bias)),
                multisample: Default::default(),
                fragment: masked.then_some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_masked"),
                    compilation_options: Default::default(),
                    targets: &[],
                }),
                multiview_mask: None,
                cache: None,
            })
    }

    fn sky(&self) -> wgpu::RenderPipeline {
        let shader = self.shader(
            "sky",
            concat!(
                include_str!("shaders/frame.wgsl"),
                include_str!("shaders/sky.wgsl")
            ),
        );
        let mut depth = depth_state(false, Default::default());
        depth.depth_compare = Some(wgpu::CompareFunction::GreaterEqual);
        self.full_screen(
            &shader,
            Some(&self.sky_layout),
            HDR_FORMAT.into(),
            Some(depth),
            multisample(),
        )
    }

    fn grid(&self) -> wgpu::RenderPipeline {
        let shader = self.shader(
            "grid",
            concat!(
                include_str!("shaders/frame.wgsl"),
                include_str!("shaders/grid.wgsl")
            ),
        );
        let target = wgpu::ColorTargetState {
            format: HDR_FORMAT,
            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        };
        self.full_screen(
            &shader,
            Some(&self.sky_layout),
            target,
            Some(depth_state(false, Default::default())),
            multisample(),
        )
    }

    fn tonemap(&self) -> wgpu::RenderPipeline {
        let shader = self.shader("tonemap", include_str!("shaders/tonemap.wgsl"));
        self.full_screen(&shader, None, self.output.into(), None, Default::default())
    }

    fn full_screen(
        &self,
        shader: &wgpu::ShaderModule,
        layout: Option<&wgpu::PipelineLayout>,
        target: wgpu::ColorTargetState,
        depth_stencil: Option<wgpu::DepthStencilState>,
        multisample: wgpu::MultisampleState,
    ) -> wgpu::RenderPipeline {
        self.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("full screen"),
                layout,
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil,
                multisample,
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(target)],
                }),
                multiview_mask: None,
                cache: None,
            })
    }
}

const VERTEX_LAYOUT: wgpu::VertexBufferLayout = wgpu::VertexBufferLayout {
    array_stride: size_of::<Vertex>() as u64,
    step_mode: wgpu::VertexStepMode::Vertex,
    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2],
};

const DRAW_ORDER_LAYOUT: wgpu::VertexBufferLayout = wgpu::VertexBufferLayout {
    array_stride: size_of::<u32>() as u64,
    step_mode: wgpu::VertexStepMode::Instance,
    attributes: &wgpu::vertex_attr_array![3 => Uint32],
};

fn multisample() -> wgpu::MultisampleState {
    wgpu::MultisampleState {
        count: SAMPLES,
        ..Default::default()
    }
}

fn depth_state(write: bool, bias: wgpu::DepthBiasState) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: DEPTH_FORMAT,
        depth_write_enabled: Some(write),
        depth_compare: Some(wgpu::CompareFunction::Greater),
        stencil: Default::default(),
        bias,
    }
}

fn depth_attachment(
    view: &wgpu::TextureView,
    store: wgpu::StoreOp,
) -> wgpu::RenderPassDepthStencilAttachment<'_> {
    wgpu::RenderPassDepthStencilAttachment {
        view,
        depth_ops: Some(wgpu::Operations {
            load: wgpu::LoadOp::Clear(0.0),
            store,
        }),
        stencil_ops: None,
    }
}

pub(crate) fn color_pass<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    label: &str,
    target: &wgpu::TextureView,
) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    })
}

fn shadow_map(device: &wgpu::Device, label: &str, size: u32, layers: usize) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: layers as u32,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}

fn entry(binding: u32, resource: wgpu::BindingResource) -> wgpu::BindGroupEntry {
    wgpu::BindGroupEntry { binding, resource }
}

fn layout_entry(
    binding: u32,
    visibility: wgpu::ShaderStages,
    ty: wgpu::BindingType,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty,
        count: None,
    }
}

fn uniform_binding() -> wgpu::BindingType {
    wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Uniform,
        has_dynamic_offset: false,
        min_binding_size: None,
    }
}

fn storage_binding() -> wgpu::BindingType {
    wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Storage { read_only: true },
        has_dynamic_offset: false,
        min_binding_size: None,
    }
}

fn texture_binding(
    sample_type: wgpu::TextureSampleType,
    view_dimension: wgpu::TextureViewDimension,
) -> wgpu::BindingType {
    wgpu::BindingType::Texture {
        sample_type,
        view_dimension,
        multisampled: false,
    }
}

fn frame_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    use wgpu::{ShaderStages as Stages, TextureSampleType::Depth, TextureViewDimension as Dim};
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("frame"),
        entries: &[
            layout_entry(0, Stages::VERTEX_FRAGMENT, uniform_binding()),
            layout_entry(1, Stages::FRAGMENT, storage_binding()),
            layout_entry(2, Stages::FRAGMENT, texture_binding(Depth, Dim::D2Array)),
            layout_entry(3, Stages::FRAGMENT, texture_binding(Depth, Dim::CubeArray)),
            layout_entry(
                4,
                Stages::FRAGMENT,
                wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
            ),
            layout_entry(5, Stages::VERTEX, storage_binding()),
        ],
    })
}

fn material_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let color = texture_binding(
        wgpu::TextureSampleType::Float { filterable: true },
        wgpu::TextureViewDimension::D2,
    );
    let mut entries = vec![
        layout_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT, uniform_binding()),
        layout_entry(
            1,
            wgpu::ShaderStages::FRAGMENT,
            wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        ),
    ];
    entries.extend((2..=6).map(|i| layout_entry(i, wgpu::ShaderStages::FRAGMENT, color)));
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("material"),
        entries: &entries,
    })
}
