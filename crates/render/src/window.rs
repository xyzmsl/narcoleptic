use std::{
    fmt::Debug,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use narcoleptic_assets::Assets;
use narcoleptic_ecs::World;
use wgpu::rwh::HasDisplayHandle;

use crate::{DrawStats, Frame, Gpu, Renderer, gpu::MakeSurface, renderer::color_pass};

#[derive(Debug, Clone, Copy)]
pub enum Presented {
    Yes { stats: DrawStats, waited: Duration },
    Skipped,
}

pub struct UiPaint {
    pub shapes: Vec<egui::ClippedPrimitive>,
    pub textures: egui::TexturesDelta,
    pub pixels_per_point: f32,
}

pub struct WindowRenderer {
    gpu: Gpu,
    renderer: Renderer,
    ui: egui_wgpu::Renderer,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    make_surface: MakeSurface,
}

impl WindowRenderer {
    pub fn new(
        display: impl HasDisplayHandle + Clone + Debug + Send + Sync + 'static,
        size: (u32, u32),
        paced: bool,
        make_surface: impl Fn(&wgpu::Instance) -> Result<wgpu::Surface<'static>> + 'static,
    ) -> Result<Self> {
        let make_surface: MakeSurface = Box::new(make_surface);
        let (gpu, surface) = Gpu::for_window(display, &make_surface)?;
        let size = (size.0.max(1), size.1.max(1));
        let mut config = surface
            .get_default_config(&gpu.adapter, size.0, size.1)
            .context("the GPU cannot draw to this window")?;
        let capabilities = surface.get_capabilities(&gpu.adapter);
        let formats = capabilities.formats;
        config.format = [
            wgpu::TextureFormat::Bgra8Unorm,
            wgpu::TextureFormat::Rgba8Unorm,
        ]
        .into_iter()
        .find(|format| formats.contains(format))
        .context("the window supports no standard color format")?;
        let mailbox = wgpu::PresentMode::Mailbox;
        config.present_mode = if paced && capabilities.present_modes.contains(&mailbox) {
            mailbox
        } else {
            wgpu::PresentMode::AutoVsync
        };
        surface.configure(&gpu.device, &config);
        Ok(Self {
            renderer: Renderer::new(&gpu, config.format, size),
            ui: egui_wgpu::Renderer::new(&gpu.device, config.format, Default::default()),
            gpu,
            surface,
            config,
            make_surface,
        })
    }

    pub fn gpu_name(&self) -> String {
        let info = self.gpu.adapter.get_info();
        format!("{} ({:?})", info.name, info.backend)
    }

    pub fn max_texture_size(&self) -> usize {
        self.gpu.device.limits().max_texture_dimension_2d as usize
    }

    pub fn resize(&mut self, (width, height): (u32, u32)) {
        if width == 0 || height == 0 || (width, height) == (self.config.width, self.config.height) {
            return;
        }
        (self.config.width, self.config.height) = (width, height);
        self.surface.configure(&self.gpu.device, &self.config);
    }

    pub fn draw(
        &mut self,
        assets: &Assets,
        world: &World,
        frame: &Frame,
        mut ui: UiPaint,
        before_present: impl FnOnce(),
    ) -> Result<Presented> {
        for (id, deltas) in ui.textures.set.drain() {
            for delta in deltas {
                self.ui
                    .update_texture(&self.gpu.device, &self.gpu.queue, id, &delta);
            }
        }
        let result = self.present(assets, world, frame, &ui, before_present);
        for id in ui.textures.free.drain() {
            self.ui.free_texture(&id);
        }
        result
    }

    fn present(
        &mut self,
        assets: &Assets,
        world: &World,
        frame: &Frame,
        ui: &UiPaint,
        before_present: impl FnOnce(),
    ) -> Result<Presented> {
        use wgpu::CurrentSurfaceTexture as Current;
        let started = Instant::now();
        let acquired = self.surface.get_current_texture();
        let waited = started.elapsed();
        let (texture, stale) = match acquired {
            Current::Success(texture) => (texture, false),
            Current::Suboptimal(texture) => (texture, true),
            Current::Timeout | Current::Occluded => return Ok(Presented::Skipped),
            Current::Outdated => {
                self.surface.configure(&self.gpu.device, &self.config);
                return Ok(Presented::Skipped);
            }
            Current::Lost => {
                self.surface = (self.make_surface)(&self.gpu.instance)?;
                self.surface.configure(&self.gpu.device, &self.config);
                return Ok(Presented::Skipped);
            }
            Current::Validation => bail!("the GPU rejected the window's surface"),
        };
        let view = texture.texture.create_view(&Default::default());
        let size = (self.config.width, self.config.height);
        let frame = &self.renderer.fit(&self.gpu, frame, size);
        let Gpu { device, queue, .. } = &self.gpu;
        let mut encoder = device.create_command_encoder(&Default::default());
        let stats = self
            .renderer
            .draw(&self.gpu, &mut encoder, &view, assets, world, frame);

        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.config.width, self.config.height],
            pixels_per_point: ui.pixels_per_point,
        };
        let mut commands = self
            .ui
            .update_buffers(device, queue, &mut encoder, &ui.shapes, &screen);
        let mut pass = color_pass(&mut encoder, "ui", &view).forget_lifetime();
        self.ui.render(&mut pass, &ui.shapes, &screen);
        drop(pass);
        commands.push(encoder.finish());
        queue.submit(commands);
        self.renderer.submitted();

        before_present();
        queue.present(texture);
        if stale {
            self.surface.configure(device, &self.config);
        }
        Ok(Presented::Yes { stats, waited })
    }
}
