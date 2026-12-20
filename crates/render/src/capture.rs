use std::sync::mpsc;

use anyhow::{Context, Result};
use narcoleptic_assets::{Assets, Image};
use narcoleptic_ecs::World;

use crate::{DrawStats, Frame, Gpu, Renderer};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

pub fn capture(
    gpu: &Gpu,
    size: (u32, u32),
    assets: &Assets,
    world: &World,
    frame: &Frame,
) -> Result<Image> {
    let mut offscreen = Offscreen::new(gpu, size);
    offscreen.draw(gpu, assets, world, frame)?;
    offscreen.read(gpu)
}

pub struct Offscreen {
    renderer: Renderer,
    texture: wgpu::Texture,
}

impl Offscreen {
    pub fn new(gpu: &Gpu, (width, height): (u32, u32)) -> Self {
        Self {
            renderer: Renderer::new(gpu, FORMAT, (width, height)),
            texture: gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("offscreen"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            }),
        }
    }

    pub fn draw(
        &mut self,
        gpu: &Gpu,
        assets: &Assets,
        world: &World,
        frame: &Frame,
    ) -> Result<DrawStats> {
        let view = self.texture.create_view(&Default::default());
        let size = (self.texture.width(), self.texture.height());
        let frame = &self.renderer.fit(gpu, frame, size);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let stats = self
            .renderer
            .draw(gpu, &mut encoder, &view, assets, world, frame);
        gpu.queue.submit([encoder.finish()]);
        self.renderer.submitted();
        gpu.wait()?;
        Ok(stats)
    }

    pub fn read(&self, gpu: &Gpu) -> Result<Image> {
        let size = self.texture.size();
        let row = size.width * 4;
        let padded_row = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("read back"),
            size: u64::from(padded_row) * u64::from(size.height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            self.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row),
                    rows_per_image: None,
                },
            },
            size,
        );
        gpu.queue.submit([encoder.finish()]);

        let (sender, receiver) = mpsc::channel();
        buffer.map_async(wgpu::MapMode::Read, .., move |result| {
            let _ = sender.send(result);
        });
        gpu.wait()?;
        receiver.recv()?.context("could not read the frame back")?;
        let mapped = buffer.get_mapped_range(..)?;
        let pixels = mapped
            .chunks(padded_row as usize)
            .flat_map(|padded| &padded[..row as usize])
            .copied()
            .collect();
        Ok(Image {
            width: size.width,
            height: size.height,
            pixels,
        })
    }
}
