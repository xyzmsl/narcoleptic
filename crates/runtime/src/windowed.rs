use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::Result;
use glam::Vec2;
use narcoleptic_core::{FixedStep, TICK_RATE};
use narcoleptic_ecs::World;
use narcoleptic_render::{GpuTimes, Presented, WindowRenderer};
use narcoleptic_scene::update_transforms;
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition},
    event::{DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    raw_window_handle::{HasDisplayHandle, RawDisplayHandle},
    window::{CursorGrabMode, Fullscreen, Window, WindowId},
};

use crate::{Game, Input, Mouse, gamepad::Gamepads, overlay::Overlay, run_ticks};

const MAX_CATCH_UP: u32 = 8;
const MAX_FRAME_TIME: f32 = 0.1;
const RETRY_DELAY: Duration = Duration::from_millis(50);
const PIXELS_PER_STEP: f32 = 50.0;
const ESCAPE_TIME: Duration = Duration::from_millis(300);

#[derive(Debug, Clone)]
pub struct WindowOptions {
    pub title: String,
    pub size: (u32, u32),
    pub fullscreen: bool,
    pub max_frames: Option<u64>,
    pub overlay: bool,
}

pub fn run(game: impl Game + 'static, mut world: World, options: WindowOptions) -> Result<()> {
    update_transforms(&mut world);
    let event_loop = EventLoop::new()?;
    let mut app = App {
        game,
        world,
        options,
        clock: FixedStep::new(TICK_RATE, MAX_CATCH_UP),
        last_update: Instant::now(),
        last_input: Instant::now(),
        input: Input::default(),
        gamepads: Gamepads::new(),
        focused: true,
        recapture: false,
        escaped: None,
        view: None,
        totals: Totals::default(),
        error: None,
    };
    event_loop.run_app(&mut app)?;
    match app.error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

struct View {
    window: Arc<Window>,
    renderer: WindowRenderer,
    overlay: Overlay,
    last_frame: Instant,
    pointer: PhysicalPosition<f64>,
    hidden_pointer: Option<PhysicalPosition<f64>>,
    retry_at: Option<Instant>,
}

impl View {
    fn capture_mouse(&mut self, capture: bool) {
        self.window.set_cursor_visible(!capture);
        if is_x11(&self.window) {
            self.hidden_pointer = capture.then_some(self.pointer);
            if !capture {
                let _ = self.window.set_cursor_position(self.pointer);
            }
            return;
        }
        let modes: &[CursorGrabMode] = if capture {
            &[CursorGrabMode::Locked, CursorGrabMode::Confined]
        } else {
            &[CursorGrabMode::None]
        };
        if !modes
            .iter()
            .any(|&m| self.window.set_cursor_grab(m).is_ok())
        {
            log::warn!("could not capture the mouse");
        }
    }

    fn keep_pointer_inside(&mut self) {
        let Some(pointer) = self.hidden_pointer else {
            return;
        };
        let size = self.window.inner_size().cast::<f64>();
        let (x, y) = (pointer.x / size.width, pointer.y / size.height);
        if !(0.25..0.75).contains(&x) || !(0.25..0.75).contains(&y) {
            let middle = PhysicalPosition::new(size.width * 0.5, size.height * 0.5);
            if self.window.set_cursor_position(middle).is_ok() {
                self.hidden_pointer = Some(middle);
            }
        }
    }
}

fn is_x11(window: &Window) -> bool {
    window.display_handle().is_ok_and(|display| {
        matches!(
            display.as_raw(),
            RawDisplayHandle::Xlib(_) | RawDisplayHandle::Xcb(_)
        )
    })
}

fn is_wayland(window: &Window) -> bool {
    window
        .display_handle()
        .is_ok_and(|display| matches!(display.as_raw(), RawDisplayHandle::Wayland(_)))
}

#[derive(Default)]
struct Totals {
    frames: u64,
    ticks: u64,
    busy: Duration,
    waited: Duration,
    gpu: GpuTimes,
    first_frame: Option<Instant>,
}

struct App<G> {
    game: G,
    world: World,
    options: WindowOptions,
    clock: FixedStep,
    last_update: Instant,
    last_input: Instant,
    input: Input,
    gamepads: Gamepads,
    focused: bool,
    recapture: bool,
    escaped: Option<Instant>,
    view: Option<View>,
    totals: Totals,
    error: Option<anyhow::Error>,
}

impl<G: Game> App<G> {
    fn open(&self, event_loop: &ActiveEventLoop) -> Result<View> {
        let (width, height) = self.options.size;
        let window = Arc::new(
            event_loop.create_window(
                Window::default_attributes()
                    .with_title(&self.options.title)
                    .with_inner_size(LogicalSize::new(width, height))
                    .with_fullscreen(
                        self.options
                            .fullscreen
                            .then_some(Fullscreen::Borderless(None)),
                    ),
            )?,
        );
        let target = window.clone();
        let renderer = WindowRenderer::new(
            event_loop.owned_display_handle(),
            window.inner_size().into(),
            is_wayland(&window),
            move |instance| Ok(instance.create_surface(target.clone())?),
        )?;
        window.request_redraw();
        Ok(View {
            overlay: Overlay::new(
                &window,
                renderer.gpu_name(),
                renderer.max_texture_size(),
                self.options.overlay,
            ),
            window,
            renderer,
            last_frame: Instant::now(),
            pointer: PhysicalPosition::default(),
            hidden_pointer: None,
            retry_at: None,
        })
    }

    fn take_input(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_input).as_secs_f32().min(MAX_FRAME_TIME);
        self.last_input = now;
        if let Some(view) = &mut self.view {
            view.keep_pointer_inside();
        }
        self.gamepads.update(&mut self.input, self.focused);
        self.game.take_input(&mut self.world, dt, &self.input);
        self.input.end_frame();
    }

    fn run_due_ticks(&mut self, drawing: bool) {
        let now = Instant::now();
        let elapsed = (now - self.last_update).mul_f32(self.game.time_scale());
        let steps = self.clock.advance(elapsed);
        self.last_update = now;
        if drawing || steps > 0 {
            self.take_input();
        }
        run_ticks(&mut self.game, &mut self.world, steps);
        self.totals.ticks += u64::from(steps);
    }

    fn draw(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        let Some(view) = &mut self.view else {
            return Ok(());
        };
        let started = Instant::now();
        let dt = (started - view.last_frame).as_secs_f32();
        view.last_frame = started;
        let alpha = self.clock.alpha();
        self.game
            .update(&mut self.world, dt.min(MAX_FRAME_TIME), alpha);
        self.follow_mouse_use();

        let Some(view) = &mut self.view else {
            return Ok(());
        };
        let ui = view
            .overlay
            .run(&view.window, &mut self.game, &mut self.world);
        let frame = self.game.frame(&self.world, alpha);
        if let Some(title) = self.game.title()
            && title != self.options.title
        {
            view.window.set_title(&title);
            self.options.title = title;
        }
        let window = &view.window;
        let mut busy = Duration::ZERO;
        let presented = view
            .renderer
            .draw(&self.game.assets(), &self.world, &frame, ui, || {
                window.pre_present_notify();
                busy = started.elapsed();
            })?;
        match presented {
            Presented::Yes { stats, waited } => {
                let busy = busy.saturating_sub(waited);
                view.overlay.count_frame(stats, busy);
                self.totals.busy += busy;
                self.totals.waited += waited;
                self.totals.gpu = self.totals.gpu + stats.gpu;
                view.retry_at = None;
                window.request_redraw();
                self.totals.frames += 1;
                self.totals.first_frame.get_or_insert_with(Instant::now);
                if Some(self.totals.frames) == self.options.max_frames {
                    event_loop.exit();
                }
            }
            Presented::Skipped => view.retry_at = Some(Instant::now() + RETRY_DELAY),
        }
        if self.game.wants_to_close() {
            event_loop.exit();
        }
        Ok(())
    }

    fn fail(&mut self, event_loop: &ActiveEventLoop, error: anyhow::Error) {
        self.error = Some(error);
        event_loop.exit();
    }

    fn set_captured(&mut self, capture: bool) {
        if let Some(view) = &mut self.view
            && capture != self.input.mouse_captured()
        {
            view.capture_mouse(capture);
            self.input.set_mouse_captured(capture);
        }
    }

    fn follow_mouse_use(&mut self) {
        match self.game.mouse() {
            Mouse::Pointer => {
                let escaped = self.escaped.take();
                let just_escaped = escaped.is_some_and(|at| at.elapsed() < ESCAPE_TIME);
                self.recapture |= self.input.mouse_captured() || just_escaped;
                self.set_captured(false);
            }
            Mouse::Look if self.recapture && self.focused => {
                self.recapture = false;
                self.set_captured(true);
            }
            Mouse::Look => {}
            Mouse::Drag => self.recapture = false,
        }
    }

    fn on_input(&mut self, event: &WindowEvent) {
        let Some(view) = &mut self.view else { return };
        let is_mouse = matches!(
            event,
            WindowEvent::CursorMoved { .. }
                | WindowEvent::MouseInput { .. }
                | WindowEvent::MouseWheel { .. }
        );
        let hidden = is_mouse && self.input.mouse_captured();
        let released = matches!(
            event,
            WindowEvent::MouseInput {
                state: ElementState::Released,
                ..
            }
        );
        let consumed = (!hidden || released) && view.overlay.on_event(&view.window, event);
        let used_by_overlay = match self.game.pointer_in_view() {
            _ if hidden => false,
            Some(inside) if is_mouse => !inside,
            Some(_) => consumed,
            None => consumed && view.overlay.visible,
        };
        match event {
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(key) = event.physical_key else {
                    return;
                };
                let down = event.state == ElementState::Pressed;
                let pressed = down && !event.repeat;
                if key == KeyCode::F1 && pressed {
                    view.overlay.visible = !view.overlay.visible;
                }
                if key == KeyCode::F11 && pressed {
                    let fullscreen = match view.window.fullscreen() {
                        Some(_) => None,
                        None => Some(Fullscreen::Borderless(None)),
                    };
                    view.window.set_fullscreen(fullscreen);
                }
                if !down || !used_by_overlay {
                    self.input.set_key(key, down);
                }
                if key == KeyCode::Escape && pressed {
                    if self.input.mouse_captured() {
                        self.escaped = Some(Instant::now());
                    }
                    self.set_captured(false);
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let down = *state == ElementState::Pressed;
                if down && used_by_overlay {
                    return;
                }
                match (self.game.mouse(), button) {
                    (Mouse::Look, _) if down && !self.input.mouse_captured() => {
                        if *button == MouseButton::Left {
                            self.set_captured(true);
                        }
                        return;
                    }
                    (Mouse::Drag, MouseButton::Right) => self.set_captured(down),
                    _ => {}
                }
                self.input.set_mouse_button(*button, down);
            }
            WindowEvent::CursorLeft { .. } => self.input.set_pointer(None),
            WindowEvent::CursorMoved { position, .. } => {
                let place = Vec2::new(position.x as f32, position.y as f32);
                self.input.set_pointer(Some(place));
                if !self.input.mouse_captured() {
                    view.pointer = *position;
                } else if let Some(hidden) = &mut view.hidden_pointer {
                    *hidden = *position;
                }
            }
            WindowEvent::MouseWheel { delta, .. } if !used_by_overlay => {
                self.input.add_scroll(match delta {
                    MouseScrollDelta::LineDelta(_, y) => *y,
                    MouseScrollDelta::PixelDelta(position) => position.y as f32 / PIXELS_PER_STEP,
                });
            }
            WindowEvent::Focused(focused) => {
                self.focused = *focused;
                if !focused {
                    self.set_captured(false);
                    self.input.release_all();
                }
            }
            _ => {}
        }
    }
}

impl<G: Game> ApplicationHandler for App<G> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.view.is_some() {
            return;
        }
        match self.open(event_loop) {
            Ok(view) => {
                self.view = Some(view);
                self.last_update = Instant::now();
            }
            Err(error) => self.fail(event_loop, error),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        self.on_input(&event);
        match event {
            WindowEvent::CloseRequested if self.game.may_close() => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(view) = &mut self.view {
                    view.renderer.resize(size.into());
                    view.window.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                self.run_due_ticks(true);
                if let Err(error) = self.draw(event_loop) {
                    self.fail(event_loop, error);
                }
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta: (x, y) } = event {
            self.input.add_motion(Vec2::new(x as f32, y as f32));
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.run_due_ticks(false);
        let mut wake = Instant::now() + self.clock.until_next();
        if let Some(view) = &mut self.view
            && let Some(retry_at) = view.retry_at
        {
            if retry_at <= Instant::now() {
                view.retry_at = None;
                view.window.request_redraw();
            } else {
                wake = wake.min(retry_at);
            }
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(wake));
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        if let Some(first_frame) = self.totals.first_frame {
            let seconds = first_frame.elapsed().as_secs_f64().max(f64::EPSILON);
            log::info!(
                "{} frames and {} ticks in {seconds:.2} s ({:.0} fps, {:.0} ticks/s)",
                self.totals.frames,
                self.totals.ticks,
                self.totals.frames as f64 / seconds,
                self.totals.ticks as f64 / seconds,
            );
            let per_frame = 1.0 / self.totals.frames.max(1) as f32;
            log::info!(
                "per frame: {:.1} ms CPU, {:.1} ms GPU, {:.1} ms waiting for the display",
                self.totals.busy.as_secs_f32() * 1000.0 * per_frame,
                self.totals.gpu.total() * per_frame,
                self.totals.waited.as_secs_f32() * 1000.0 * per_frame,
            );
        }
    }
}
