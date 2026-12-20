use std::collections::{BTreeMap, HashMap};

use glam::{Vec2, Vec3};
use narcoleptic_assets::Assets;
use narcoleptic_ecs::Entity;
use narcoleptic_runtime::{
    Controls, Input, KeyCode, MouseButton, PadButton,
    egui::{
        self, Color32, CornerRadius, FontId, Galley, Painter, Pos2, Rect, Stroke, StrokeKind,
        TextureHandle, TextureOptions, pos2, text::LayoutJob, vec2,
    },
};
use narcoleptic_script::{Element, Kind, Panel, Style, UiChange, UiEvent};

const FULL_HEIGHT: f32 = 1080.0;
const TEXT_SIZE: f32 = 24.0;
const GAP: f32 = 8.0;
const BUTTON_PADDING: f32 = 12.0;
const PANEL_PADDING: f32 = 16.0;
const RADIUS: f32 = 6.0;
const FIRST_REPEAT: f32 = 0.4;
const NEXT_REPEAT: f32 = 0.12;
const SLIDER_STEP: f32 = 0.05;
const BUTTON: Color32 = Color32::from_rgb(44, 48, 60);
const TROUGH: Color32 = Color32::from_black_alpha(150);
const FILLED: Color32 = Color32::from_rgb(96, 190, 110);

type Spot = (String, Vec<usize>);

#[derive(Debug, Clone)]
struct Placed {
    spot: Spot,
    rect: Rect,
    value: Option<f32>,
}

#[derive(Default)]
pub struct GameUi {
    placed: Vec<Placed>,
    menu: Option<String>,
    focus: Option<Spot>,
    dragged: Option<Spot>,
    pointer: Option<Pos2>,
    heading: Vec2,
    repeat: f32,
    images: HashMap<String, Option<TextureHandle>>,
    generation: u64,
}

#[derive(Debug, Default)]
pub struct Handled {
    pub events: Vec<UiEvent>,
    pub used_pointer: bool,
}

pub fn top_menu(panels: &BTreeMap<String, Panel>) -> Option<&String> {
    let menus = panels.iter().filter(|(_, panel)| panel.menu);
    menus
        .max_by_key(|(_, panel)| panel.order)
        .map(|(name, _)| name)
}

impl GameUi {
    pub fn handle(
        &mut self,
        input: &Input,
        controls: &Controls,
        pointer: Option<Pos2>,
        dt: f32,
    ) -> Handled {
        let mut handled = Handled::default();
        let moved = pointer != self.pointer;
        self.pointer = pointer;
        let hovered = pointer.and_then(|at| {
            let mut found = self.placed.iter().rev();
            found.find(|placed| placed.rect.contains(at)).cloned()
        });
        if let Some(hovered) = &hovered
            && (moved || self.menu.is_none())
        {
            self.focus = Some(hovered.spot.clone());
        } else if self.menu.is_none() {
            self.focus = None;
        }
        if !input.mouse_button(MouseButton::Left) {
            self.dragged = None;
        }
        if input.mouse_button_pressed(MouseButton::Left)
            && let Some(hovered) = &hovered
        {
            handled.used_pointer = true;
            if hovered.value.is_some() {
                self.dragged = Some(hovered.spot.clone());
            } else {
                handled.events.push(event(&hovered.spot, UiChange::Clicked));
            }
        }
        if let Some(spot) = &self.dragged {
            handled.used_pointer = true;
            let placed = self.placed.iter().find(|placed| placed.spot == *spot);
            if let (Some(placed), Some(at)) = (placed, pointer) {
                let value = (at.x - placed.rect.left()) / placed.rect.width().max(1.0);
                let value = value.clamp(0.0, 1.0);
                if placed.value != Some(value) {
                    handled.events.push(event(spot, UiChange::Moved(value)));
                }
            }
        }
        let Some(menu) = self.menu.clone() else {
            return handled;
        };
        if input.key_pressed(KeyCode::Escape) || input.pad_button_pressed(PadButton::East) {
            handled
                .events
                .push(event(&(menu, vec![]), UiChange::Cancelled));
            return handled;
        }
        if let Some(step) = self.step(input, controls, dt) {
            self.move_focus(step, &mut handled.events);
        }
        let activates = input.key_pressed(KeyCode::Enter)
            || input.key_pressed(KeyCode::NumpadEnter)
            || input.key_pressed(KeyCode::Space)
            || input.pad_button_pressed(PadButton::South);
        let focused = self
            .placed
            .iter()
            .find(|placed| Some(&placed.spot) == self.focus.as_ref());
        if let Some(focused) = focused.filter(|placed| activates && placed.value.is_none()) {
            handled.events.push(event(&focused.spot, UiChange::Clicked));
        }
        handled
    }

    fn step(&mut self, input: &Input, controls: &Controls, dt: f32) -> Option<Vec2> {
        let on = |key, button| f32::from(u8::from(input.key(key) || input.pad_button(button)));
        let arrows = Vec2::new(
            on(KeyCode::ArrowRight, PadButton::DPadRight)
                - on(KeyCode::ArrowLeft, PadButton::DPadLeft),
            on(KeyCode::ArrowDown, PadButton::DPadDown) - on(KeyCode::ArrowUp, PadButton::DPadUp),
        );
        let stick = controls.stick(input, "move") * Vec2::new(1.0, -1.0);
        let wanted = arrows + stick;
        let heading = if wanted.length() < 0.5 {
            Vec2::ZERO
        } else if wanted.x.abs() > wanted.y.abs() {
            Vec2::new(wanted.x.signum(), 0.0)
        } else {
            Vec2::new(0.0, wanted.y.signum())
        };
        let changed = heading != self.heading;
        self.heading = heading;
        self.repeat -= dt;
        if heading == Vec2::ZERO || (!changed && self.repeat > 0.0) {
            return None;
        }
        self.repeat = if changed { FIRST_REPEAT } else { NEXT_REPEAT };
        Some(heading)
    }

    fn move_focus(&mut self, step: Vec2, events: &mut Vec<UiEvent>) {
        let now = self
            .placed
            .iter()
            .find(|placed| Some(&placed.spot) == self.focus.as_ref());
        let Some(now) = now else {
            self.focus = self.placed.first().map(|placed| placed.spot.clone());
            return;
        };
        if let Some(value) = now.value
            && step.x != 0.0
        {
            let value = (value + step.x * SLIDER_STEP).clamp(0.0, 1.0);
            events.push(event(&now.spot, UiChange::Moved(value)));
            return;
        }
        let away = |other: &Placed| {
            let way = other.rect.center() - now.rect.center();
            let way = Vec2::new(way.x, way.y);
            let apart =
                |a: egui::Rangef, b: egui::Rangef| (b.min - a.max).max(a.min - b.max).max(0.0);
            let (a, b) = (now.rect, other.rect);
            let gap = if step.x != 0.0 {
                apart(a.y_range(), b.y_range())
            } else {
                apart(a.x_range(), b.x_range())
            };
            (way.dot(step), gap * 2.0 + way.dot(step.perp()).abs() * 0.1)
        };
        let others = || self.placed.iter().filter(|other| other.spot != now.spot);
        let ahead = others().filter(|other| away(other).0 > 1.0).min_by(|a, b| {
            let cost = |placed: &Placed| {
                let (along, across) = away(placed);
                along + across
            };
            cost(a).total_cmp(&cost(b))
        });
        let around = || {
            others()
                .filter(|other| away(other).0 < -1.0)
                .min_by(|a, b| away(a).0.total_cmp(&away(b).0))
        };
        if let Some(next) = ahead.or_else(around) {
            self.focus = Some(next.spot.clone());
        }
    }

    pub fn draw(
        &mut self,
        painter: &Painter,
        screen: Rect,
        assets: &Assets,
        panels: &BTreeMap<String, Panel>,
        place: &dyn Fn(Entity, Vec3) -> Option<Pos2>,
    ) {
        if self.generation != assets.generation() {
            self.generation = assets.generation();
            self.images.clear();
        }
        let menu = top_menu(panels).cloned();
        if menu != self.menu {
            self.menu.clone_from(&menu);
            self.focus = None;
            self.dragged = None;
        }
        self.placed.clear();
        let mut sorted: Vec<_> = panels.iter().collect();
        sorted.sort_by_key(|(_, panel)| (panel.menu, panel.order));
        let scale = screen.height() / FULL_HEIGHT;
        for (name, panel) in sorted {
            self.load_images(painter, assets, &panel.element);
            if panel.dim > 0.0 {
                painter.rect_filled(screen, 0.0, Color32::from_black_alpha(part(panel.dim)));
            }
            let mut drawing = Drawing {
                painter,
                scale,
                images: &self.images,
                placed: &mut self.placed,
                panel: name,
                focus: self.focus.as_ref(),
                active: menu.as_ref().is_none_or(|menu| menu == name),
            };
            let size = drawing.measure(&panel.element, screen.width());
            let corner = match panel.over {
                Some(entity) => {
                    let Some(at) = place(entity, panel.offset) else {
                        continue;
                    };
                    at - vec2(size.x * 0.5, size.y)
                }
                None => {
                    let inside = screen.shrink(panel.margin * scale);
                    let [x, y] = panel.at;
                    inside.min + (inside.size() - size) * vec2(x, y)
                }
            };
            let rect = Rect::from_min_size(corner, size);
            drawing.draw(&panel.element, rect, &mut Vec::new(), 1.0);
        }
        let focus_is_there = self
            .placed
            .iter()
            .any(|p| Some(&p.spot) == self.focus.as_ref());
        if menu.is_some() && !focus_is_there {
            self.focus = self.placed.first().map(|placed| placed.spot.clone());
        }
    }

    fn load_images(&mut self, painter: &Painter, assets: &Assets, element: &Element) {
        if let Kind::Image(file) = &element.kind
            && !self.images.contains_key(file)
        {
            let image = assets
                .image(file)
                .inspect_err(|error| log::error!("{error:#}"));
            let texture = image.ok().map(|image| {
                let size = [image.width as usize, image.height as usize];
                let image = egui::ColorImage::from_rgba_unmultiplied(size, &image.pixels);
                let options = TextureOptions::LINEAR;
                painter.ctx().load_texture(file.clone(), image, options)
            });
            self.images.insert(file.clone(), texture);
        }
        for child in &element.children {
            self.load_images(painter, assets, child);
        }
    }
}

fn event((panel, path): &Spot, change: UiChange) -> UiEvent {
    UiEvent {
        panel: panel.clone(),
        path: path.clone(),
        change,
    }
}

fn part(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn color(color: [f32; 4], fade: f32) -> Color32 {
    let [r, g, b, a] = color;
    Color32::from_rgba_unmultiplied(part(r), part(g), part(b), part(a * fade))
}

struct Drawing<'a> {
    painter: &'a Painter,
    scale: f32,
    images: &'a HashMap<String, Option<TextureHandle>>,
    placed: &'a mut Vec<Placed>,
    panel: &'a str,
    focus: Option<&'a Spot>,
    active: bool,
}

impl Drawing<'_> {
    fn gap(&self, style: &Style) -> f32 {
        style.gap.unwrap_or(GAP) * self.scale
    }

    fn padding(&self, element: &Element) -> f32 {
        let usual = match element.kind {
            Kind::Button(_) => BUTTON_PADDING,
            Kind::Column | Kind::Row | Kind::Grid(_) | Kind::Stack
                if element.style.background.is_some() =>
            {
                PANEL_PADDING
            }
            _ => 0.0,
        };
        element.style.padding.unwrap_or(usual) * self.scale
    }

    fn text(&self, text: &str, style: &Style, wrap: f32, fade: f32) -> std::sync::Arc<Galley> {
        let font = FontId::proportional((style.size.unwrap_or(TEXT_SIZE) * self.scale).max(1.0));
        let shade = color(style.color.unwrap_or([1.0; 4]), fade);
        let wrap = if style.wrap { wrap } else { f32::INFINITY };
        let mut job = LayoutJob::simple(text.to_owned(), font, shade, wrap);
        job.halign = match style.align {
            Some(align) if align > 0.75 => egui::Align::RIGHT,
            Some(align) if align > 0.25 => egui::Align::Center,
            _ => egui::Align::LEFT,
        };
        self.painter.layout_job(job)
    }

    fn measure(&self, element: &Element, most: f32) -> egui::Vec2 {
        let style = &element.style;
        let fixed = |length: Option<f32>| length.map(|length| length * self.scale);
        let (width, height) = (fixed(style.width), fixed(style.height));
        let padding = self.padding(element) * 2.0;
        let inside = width.unwrap_or(most).min(most.max(1.0)) - padding;
        let sizes = || {
            let children = element.children.iter();
            children.map(|child| self.measure(child, inside))
        };
        let gaps = self.gap(style) * element.children.len().saturating_sub(1) as f32;
        let content = match &element.kind {
            Kind::Column => sizes().fold(vec2(0.0, gaps), |all, size| {
                vec2(all.x.max(size.x), all.y + size.y)
            }),
            Kind::Row => sizes().fold(vec2(gaps, 0.0), |all, size| {
                vec2(all.x + size.x, all.y.max(size.y))
            }),
            Kind::Grid(columns) => {
                let cell = sizes().fold(egui::Vec2::ZERO, egui::Vec2::max);
                let columns = (*columns).min(element.children.len().max(1));
                let rows = element.children.len().div_ceil(columns);
                let gap = self.gap(style);
                vec2(
                    cell.x * columns as f32 + gap * (columns - 1) as f32,
                    cell.y * rows as f32 + gap * rows.saturating_sub(1) as f32,
                )
            }
            Kind::Stack | Kind::Button(_) => sizes().fold(egui::Vec2::ZERO, egui::Vec2::max),
            Kind::Text(text) => self.text(text, style, inside, 1.0).size(),
            Kind::Bar(_) => vec2(200.0, 16.0) * self.scale,
            Kind::Slider(..) => vec2(240.0, 24.0) * self.scale,
            Kind::Space => egui::Vec2::ZERO,
            Kind::Image(file) => {
                let texture = self.images.get(file).and_then(Option::as_ref);
                let size =
                    texture.map_or(vec2(64.0, 64.0), TextureHandle::resolution_vec2) * self.scale;
                match (width, height) {
                    (Some(width), None) => size * (width / size.x.max(1.0)),
                    (None, Some(height)) => size * (height / size.y.max(1.0)),
                    _ => size,
                }
            }
        };
        vec2(
            width.unwrap_or(content.x + padding),
            height.unwrap_or(content.y + padding),
        )
    }

    fn draw(&mut self, element: &Element, rect: Rect, path: &mut Vec<usize>, fade: f32) {
        let style = &element.style;
        let fade = fade * style.opacity.unwrap_or(1.0) * if style.disabled { 0.45 } else { 1.0 };
        let usual = match element.kind {
            Kind::Text(_) | Kind::Image(_) | Kind::Space => 0.0,
            _ => RADIUS,
        };
        let radius = CornerRadius::same(
            (style.radius.unwrap_or(usual) * self.scale).clamp(0.0, 255.0) as u8,
        );
        let background = style.background.map(|shade| color(shade, fade));
        let inside = rect.shrink(self.padding(element));
        match &element.kind {
            Kind::Button(_) => {
                let focused = self.place(element, rect, path, None);
                let mut shade = background.unwrap_or(BUTTON.gamma_multiply(fade));
                if focused {
                    shade = shade.lerp_to_gamma(Color32::WHITE.gamma_multiply(fade), 0.2);
                }
                self.painter.rect_filled(rect, radius, shade);
                if focused {
                    let edge = Stroke::new((2.0 * self.scale).max(1.0), Color32::WHITE);
                    self.painter
                        .rect_stroke(rect, radius, edge, StrokeKind::Outside);
                }
                let active = std::mem::take(&mut self.active);
                for child in &element.children {
                    let size = self.measure(child, inside.width());
                    let at = Rect::from_center_size(inside.center(), size);
                    self.draw(child, at, &mut Vec::new(), fade);
                }
                self.active = active;
                return;
            }
            Kind::Bar(value) | Kind::Slider(value, _) => {
                let trough = background.unwrap_or(TROUGH.gamma_multiply(fade));
                let filled = style.color.map(|shade| color(shade, fade));
                let filled = filled.unwrap_or(FILLED.gamma_multiply(fade));
                self.painter.rect_filled(rect, radius, trough);
                let right = rect.left() + rect.width() * value;
                let part = Rect::from_min_max(rect.min, pos2(right, rect.bottom()));
                self.painter
                    .with_clip_rect(part.intersect(self.painter.clip_rect()))
                    .rect_filled(rect, radius, filled);
                if matches!(element.kind, Kind::Slider(..)) {
                    let focused = self.place(element, rect, path, Some(*value));
                    let knob = pos2(right, rect.center().y);
                    let size = rect.height() * if focused { 0.7 } else { 0.55 };
                    let white = Color32::WHITE.gamma_multiply(fade);
                    self.painter.circle_filled(knob, size, white);
                }
                return;
            }
            _ => {}
        }
        if let Some(background) = background {
            self.painter.rect_filled(rect, radius, background);
        }
        let gap = self.gap(style);
        let mut at = inside.min;
        for (i, child) in element.children.iter().enumerate() {
            let mut size = self.measure(child, inside.width());
            let corner = match &element.kind {
                Kind::Column => {
                    let stretches = match child.kind {
                        Kind::Button(_) | Kind::Bar(_) | Kind::Slider(..) => true,
                        Kind::Text(_) => child.style.align.is_some(),
                        _ => false,
                    };
                    if stretches && child.style.width.is_none() {
                        size.x = inside.width();
                    }
                    let align = style.align.unwrap_or(0.0);
                    let corner = pos2(at.x + (inside.width() - size.x) * align, at.y);
                    at.y += size.y + gap;
                    corner
                }
                Kind::Row => {
                    let align = style.align.unwrap_or(0.5);
                    let corner = pos2(at.x, at.y + (inside.height() - size.y) * align);
                    at.x += size.x + gap;
                    corner
                }
                Kind::Grid(columns) => {
                    let columns = (*columns).min(element.children.len());
                    let rows = element.children.len().div_ceil(columns);
                    let cell = vec2(
                        (inside.width() - gap * (columns - 1) as f32) / columns as f32,
                        (inside.height() - gap * (rows - 1) as f32) / rows as f32,
                    );
                    let (x, y) = ((i % columns) as f32, (i / columns) as f32);
                    if matches!(child.kind, Kind::Button(_) | Kind::Stack) {
                        size = cell;
                    }
                    inside.min + vec2(x, y) * (cell + vec2(gap, gap)) + (cell - size) * 0.5
                }
                _ => inside.center() - size * 0.5,
            };
            path.push(i);
            self.draw(child, Rect::from_min_size(corner, size), path, fade);
            path.pop();
        }
        match &element.kind {
            Kind::Text(text) => {
                let galley = self.text(text, style, inside.width(), fade);
                let x = inside.left() + inside.width() * style.align.unwrap_or(0.0);
                let y = inside.center().y - galley.size().y * 0.5;
                self.painter.galley(pos2(x, y), galley, Color32::WHITE);
            }
            Kind::Image(file) => {
                let tint = color(style.color.unwrap_or([1.0; 4]), fade);
                match self.images.get(file).and_then(Option::as_ref) {
                    Some(texture) => {
                        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                        self.painter.image(texture.id(), inside, whole, tint);
                    }
                    None => {
                        let missing = Color32::from_rgb(200, 60, 160).gamma_multiply(fade);
                        self.painter.rect_filled(inside, 0.0, missing);
                    }
                }
            }
            _ => {}
        }
    }

    fn place(&mut self, element: &Element, rect: Rect, path: &[usize], value: Option<f32>) -> bool {
        if !self.active || element.style.disabled {
            return false;
        }
        let spot = (self.panel.to_owned(), path.to_vec());
        let focused = self.focus == Some(&spot);
        self.placed.push(Placed { spot, rect, value });
        focused
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use narcoleptic_ecs::{Registry, World};
    use narcoleptic_runtime::egui::{Context, RawInput};
    use narcoleptic_scene::Scripts;
    use narcoleptic_script::{ScriptRunner, Side};

    use super::*;

    const MENU: &str = "
        local t = {}
        function t:start()
            local function nothing() end
            ui.show('menu', ui.column({
                ui.text('Title', { size = 50, align = 'center' }),
                ui.row({ ui.button('A', nothing), ui.button('B', nothing) }),
                ui.slider(0.5, nothing),
                ui.button('Off', nothing, { disabled = true }),
                ui.grid({ columns = 2, ui.button('C', nothing), ui.button('D', nothing) }),
            }), { menu = true, at = 'top left', margin = 0 })
            ui.show('bar', ui.bar(0.5), { over = self.entity, offset = vector.create(0, 2, 0) })
            ui.show('under', ui.button('Below', nothing), { at = 'bottom right' })
        end
        return t
    ";

    struct Sample {
        ui: GameUi,
        scripts: ScriptRunner,
        controls: Controls,
        assets: Rc<Assets>,
        context: Context,
        folder: std::path::PathBuf,
    }

    impl Drop for Sample {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    impl Sample {
        fn new(name: &str) -> Self {
            let name = format!("narcoleptic-ui-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("menu.client.luau"), MENU).unwrap();
            let assets = Rc::new(Assets::new(&folder));
            let mut registry = Registry::default();
            narcoleptic_scene::register_components(&mut registry);
            let mut scripts = ScriptRunner::new(Side::Client, registry, assets.clone());
            let mut world = World::new();
            world.spawn((Scripts(vec!["menu.client.luau".into()]),));
            scripts.tick(&mut world, 0.1);
            assert_eq!(scripts.problem(), None);
            let mut sample = Self {
                ui: GameUi::default(),
                scripts,
                controls: Controls::parse(crate::DEFAULT_CONTROLS).unwrap(),
                assets,
                context: Context::default(),
                folder,
            };
            sample.draw();
            sample
        }

        fn draw(&mut self) {
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0));
            let input = RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let Self {
                ui,
                scripts,
                assets,
                context,
                ..
            } = self;
            let mut output = context.run_ui(input, |root| {
                let place = |_, offset: Vec3| Some(pos2(960.0, 540.0 - offset.y * 10.0));
                let painter = root.ctx().debug_painter();
                ui.draw(&painter, screen, assets, &scripts.panels(), &place);
            });
            output.textures_delta.clear();
        }

        fn handle(&mut self, input: &Input, pointer: Option<Pos2>) -> Vec<(Vec<usize>, UiChange)> {
            let handled = self.ui.handle(input, &self.controls, pointer, 0.01);
            handled
                .events
                .into_iter()
                .map(|event| (event.path, event.change))
                .collect()
        }

        fn tap(&mut self, key: KeyCode) -> Vec<(Vec<usize>, UiChange)> {
            let mut input = Input::default();
            input.set_key(key, true);
            let events = self.handle(&input, None);
            self.handle(&Input::default(), None);
            events
        }

        fn focus(&self) -> Vec<usize> {
            self.ui.focus.clone().unwrap().1
        }
    }

    #[test]
    fn menus_work_with_keys_and_gamepads() {
        let mut sample = Sample::new("keys");
        assert_eq!(sample.focus(), [1, 0]);
        for (key, expected) in [
            (KeyCode::ArrowRight, vec![1, 1]),
            (KeyCode::KeyA, vec![1, 0]),
            (KeyCode::KeyS, vec![2]),
            (KeyCode::ArrowDown, vec![4, 1]),
            (KeyCode::ArrowLeft, vec![4, 0]),
            (KeyCode::ArrowRight, vec![4, 1]),
            (KeyCode::ArrowDown, vec![1, 0]),
            (KeyCode::ArrowUp, vec![4, 0]),
            (KeyCode::ArrowUp, vec![2]),
        ] {
            assert_eq!(sample.tap(key), []);
            assert_eq!(sample.focus(), expected, "{key:?}");
        }
        let moved = sample.tap(KeyCode::ArrowRight);
        assert_eq!(moved, [(vec![2], UiChange::Moved(0.55))]);
        sample.tap(KeyCode::ArrowDown);
        let clicked = sample.tap(KeyCode::Enter);
        assert_eq!(clicked, [(vec![4, 1], UiChange::Clicked)]);

        let mut input = Input::default();
        input.set_pad_button(PadButton::South, true);
        let clicked = sample.handle(&input, None);
        assert_eq!(clicked, [(vec![4, 1], UiChange::Clicked)]);
        input.release_all();
        input.set_pad_button(PadButton::East, true);
        let events = sample.handle(&input, None);
        assert_eq!(events, [(vec![], UiChange::Cancelled)]);

        input.release_all();
        input.set_sticks(Vec2::NEG_Y, Vec2::ZERO);
        let mut steps = 0;
        let mut last = sample.focus();
        for _ in 0..100 {
            sample.handle(&input, None);
            steps += usize::from(sample.focus() != last);
            last = sample.focus();
        }
        assert!((4..=7).contains(&steps), "{steps} steps in a second");
    }

    #[test]
    fn menus_work_with_the_mouse() {
        let mut sample = Sample::new("mouse");
        let rect = |sample: &Sample, path: &[usize]| {
            let mut placed = sample.ui.placed.iter();
            placed.find(|placed| placed.spot.1 == path).unwrap().rect
        };
        assert_eq!(sample.ui.placed.len(), 5, "only the menu can be used");
        let (a, b) = (rect(&sample, &[1, 0]), rect(&sample, &[1, 1]));
        assert!(b.left() > a.right() && (a.center().y - b.center().y).abs() < 1.0);
        let slider = rect(&sample, &[2]);
        assert!(slider.top() > a.bottom());
        let (c, d) = (rect(&sample, &[4, 0]), rect(&sample, &[4, 1]));
        assert_eq!(c.size(), d.size());

        let mut input = Input::default();
        assert_eq!(sample.handle(&input, Some(b.center())), []);
        assert_eq!(sample.focus(), [1, 1]);
        input.set_mouse_button(MouseButton::Left, true);
        let clicked = sample.handle(&input, Some(b.center()));
        assert_eq!(clicked, [(vec![1, 1], UiChange::Clicked)]);
        input.end_frame();
        assert_eq!(sample.handle(&input, Some(b.center())), [], "only once");

        input.release_all();
        input.set_mouse_button(MouseButton::Left, true);
        let at = pos2(slider.left() + slider.width() * 0.25, slider.center().y);
        let moved = sample.handle(&input, Some(at));
        let [(path, UiChange::Moved(value))] = &moved[..] else {
            panic!("{moved:?}");
        };
        assert!(*path == [2] && (value - 0.25).abs() < 1e-3);
        input.end_frame();
        let far = pos2(slider.right() + 500.0, 900.0);
        let moved = sample.handle(&input, Some(far));
        assert_eq!(moved, [(vec![2], UiChange::Moved(1.0))]);
    }
}
