use std::time::{Duration, Instant};

use narcoleptic_ecs::World;
use narcoleptic_render::{DrawStats, GpuTimes, UiPaint};
use winit::{event::WindowEvent, window::Window};

use crate::Game;

const REFRESH: Duration = Duration::from_millis(500);

pub struct Overlay {
    pub visible: bool,
    pub stats: DrawStats,
    gpu: GpuTimes,
    gpu_sum: GpuTimes,
    state: egui_winit::State,
    gpu_name: String,
    since: Instant,
    frames: u32,
    busy: Duration,
    frame_rate: f32,
    cpu_ms: f32,
}

impl Overlay {
    pub fn new(window: &Window, gpu_name: String, max_texture_size: usize) -> Self {
        let context = egui::Context::default();
        let viewport = context.viewport_id();
        Self {
            visible: true,
            stats: DrawStats::default(),
            gpu: GpuTimes::default(),
            gpu_sum: GpuTimes::default(),
            state: egui_winit::State::new(
                context,
                viewport,
                window,
                Some(window.scale_factor() as f32),
                window.theme(),
                Some(max_texture_size),
            ),
            gpu_name,
            since: Instant::now(),
            frames: 0,
            busy: Duration::ZERO,
            frame_rate: 0.0,
            cpu_ms: 0.0,
        }
    }

    pub fn on_event(&mut self, window: &Window, event: &WindowEvent) -> bool {
        self.state.on_window_event(window, event).consumed && self.visible
    }

    pub fn count_frame(&mut self, stats: DrawStats, busy: Duration) {
        self.stats = stats;
        self.frames += 1;
        self.busy += busy;
        self.gpu_sum = self.gpu_sum + stats.gpu;
        let elapsed = self.since.elapsed();
        if elapsed >= REFRESH {
            self.frame_rate = self.frames as f32 / elapsed.as_secs_f32();
            self.cpu_ms = self.busy.as_secs_f32() * 1000.0 / self.frames as f32;
            self.gpu = self.gpu_sum * (1.0 / self.frames as f32);
            self.gpu_sum = GpuTimes::default();
            self.since = Instant::now();
            self.frames = 0;
            self.busy = Duration::ZERO;
        }
    }

    pub fn run(&mut self, window: &Window, game: &mut impl Game, world: &mut World) -> UiPaint {
        let input = self.state.take_egui_input(window);
        let context = self.state.egui_ctx().clone();
        let output = context.run_ui(input, |ui| {
            game.screen_ui(world, ui.ctx());
            if self.visible {
                self.contents(ui.ctx(), game, world);
            }
        });
        self.state
            .handle_platform_output(window, output.platform_output);
        UiPaint {
            shapes: context.tessellate(output.shapes, output.pixels_per_point),
            textures: output.textures_delta,
            pixels_per_point: output.pixels_per_point,
        }
    }

    fn contents(&self, context: &egui::Context, game: &mut impl Game, world: &mut World) {
        egui::Window::new("Debug (F1)")
            .default_pos([12.0, 12.0])
            .resizable(false)
            .show(context, |ui| {
                let stats = &self.stats;
                ui.label(&self.gpu_name);
                ui.label(format!(
                    "{:.0} fps, {:.1} ms CPU, {:.1} ms GPU",
                    self.frame_rate,
                    self.cpu_ms,
                    self.gpu.total()
                ));
                ui.label(format!(
                    "GPU: shadows {:.1}, world {:.1}, tonemap {:.1} ms",
                    self.gpu.shadows, self.gpu.world, self.gpu.tonemap
                ));
                ui.label(format!(
                    "{} entities, {} of {} objects visible",
                    world.len(),
                    stats.visible_objects,
                    stats.objects
                ));
                ui.label(format!(
                    "{} triangles, {} draw calls",
                    stats.visible_triangles, stats.draw_calls
                ));
                ui.separator();
                game.debug_ui(world, ui);
            });
    }
}
