use glam::{Quat, Vec3};
use narcoleptic_assets::Assets;
use narcoleptic_ecs::World;
use narcoleptic_physics::{Character, Collider, ColliderShape};
use narcoleptic_runtime::{
    FlyCamera,
    egui::{self, Align2, Color32, FontId, Painter, PointerButton, Pos2, Rect, Stroke, Ui, vec2},
};
use narcoleptic_scene::{GlobalTransform, Transform};

use crate::{
    document::{Document, Id, tidy},
    files::Item,
    gizmo::{Drag, Gizmo, Mode, Motion, Snap},
    pick::{Meshes, corners},
    stage::Stage,
    view::View,
};

const SELECTED: Color32 = Color32::from_rgb(255, 170, 40);
const SOLID: Color32 = Color32::from_rgb(90, 220, 130);
const ICON: f32 = 13.0;
const FARTHEST_ICON: f32 = 80.0;
const DROP_DISTANCE: f32 = 6.0;
const CIRCLE: usize = 32;
const MOST_OUTLINES: usize = 500;

pub struct Viewport {
    pub rect: Rect,
    pub mode: Mode,
    pub local: bool,
    pub snap: bool,
    pub steps: Snap,
    pub hovered: bool,
    drag: Option<Moving>,
}

struct Moving {
    drag: Drag,
    starts: Vec<Start>,
}

struct Start {
    id: Id,
    transform: Transform,
    place: Vec3,
    above: glam::Affine3A,
}

pub struct Scene<'a> {
    pub document: &'a mut Document,
    pub stage: &'a Stage,
    pub world: &'a World,
    pub assets: &'a Assets,
    pub meshes: &'a Meshes,
    pub selected: &'a [Id],
}

pub enum ViewAction {
    Select {
        id: Option<Id>,
        add: bool,
    },
    Drop {
        item: Item,
        at: Vec3,
        onto: Option<Id>,
    },
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            rect: Rect::ZERO,
            mode: Mode::Move,
            local: false,
            snap: false,
            steps: Snap::default(),
            hovered: false,
            drag: None,
        }
    }
}

impl Viewport {
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn cancel(&mut self, document: &mut Document) {
        if self.drag.take().is_some() {
            document.abandon();
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        camera: &mut FlyCamera,
        mut scene: Scene,
    ) -> Option<ViewAction> {
        self.rect = ui.max_rect();
        let response = ui.allocate_rect(self.rect, egui::Sense::click_and_drag());
        self.hovered = response.contains_pointer();
        if self.rect.width() < 2.0 || self.rect.height() < 2.0 {
            return None;
        }
        if response.is_pointer_button_down_on() {
            ui.memory_mut(|memory| {
                if let Some(focused) = memory.focused() {
                    memory.surrender_focus(focused);
                }
            });
        }
        if response.dragged_by(PointerButton::Middle) {
            let (right, up) = camera.camera().axes();
            let target = scene
                .selected
                .first()
                .and_then(|&id| place_of(&scene, id))
                .unwrap_or(camera.position + camera.direction() * 10.0);
            let size = View::new(camera.camera(), self.rect)
                .length_of_point(target)
                .clamp(0.002, 0.1);
            let moved = response.drag_delta() * size;
            camera.position += up * moved.y - right * moved.x;
        }
        let view = View::new(camera.camera(), self.rect);
        let painter = ui.painter_at(self.rect);
        self.outlines(&painter, &view, &scene);
        let over_icon = self.icons(&painter, &view, &scene, response.hover_pos());
        let pointer = ui.input(|input| input.pointer.latest_pos());
        let mut action = None;

        let held = self.gizmo(ui, &view, &painter, &mut scene, &response, pointer);

        if response.clicked() && !held {
            let at = response.interact_pointer_pos();
            let id = over_icon.or_else(|| Some(self.hit(&view, &scene, at?)?.0));
            let add = ui.input(|input| input.modifiers.command || input.modifiers.shift);
            action = Some(ViewAction::Select { id, add });
        }
        if let (Some(_), Some(at)) = (response.dnd_hover_payload::<Item>(), pointer) {
            let (point, _) = self.drop_point(&view, &scene, at);
            if let Some(at) = view.project(point) {
                painter.circle_stroke(at, 7.0, Stroke::new(2.0, SELECTED));
            }
        }
        if let (Some(item), Some(at)) = (response.dnd_release_payload::<Item>(), pointer) {
            let (point, onto) = self.drop_point(&view, &scene, at);
            let at = match self.snap {
                true => {
                    ((point / self.steps.distance).round() * self.steps.distance).with_y(point.y)
                }
                false => point,
            };
            let item = (*item).clone();
            let at = tidy(at);
            action = Some(ViewAction::Drop { item, at, onto });
        }
        action
    }

    fn hit(&self, view: &View, scene: &Scene, at: Pos2) -> Option<(Id, Vec3)> {
        let ray = view.ray(at);
        let (entity, distance) = scene.meshes.pick(scene.assets, scene.world, &ray)?;
        Some((scene.stage.id(entity)?, ray.at(distance)))
    }

    fn drop_point(&self, view: &View, scene: &Scene, at: Pos2) -> (Vec3, Option<Id>) {
        if let Some((id, point)) = self.hit(view, scene, at) {
            return (point, Some(id));
        }
        let ray = view.ray(at);
        let ground = ray
            .plane(Vec3::ZERO, Vec3::Y)
            .filter(|point| point.distance(ray.origin) < 200.0);
        (ground.unwrap_or_else(|| ray.at(DROP_DISTANCE)), None)
    }

    pub fn place_ahead(&self, camera: &FlyCamera, scene: &Scene) -> Vec3 {
        let view = View::new(camera.camera(), self.rect);
        let (point, _) = self.drop_point(&view, scene, self.rect.center());
        tidy(point)
    }

    fn gizmo(
        &mut self,
        ui: &Ui,
        view: &View,
        painter: &Painter,
        scene: &mut Scene,
        response: &egui::Response,
        pointer: Option<Pos2>,
    ) -> bool {
        let (pressed, down, precise) = ui.input(|input| {
            (
                input.pointer.primary_pressed(),
                input.pointer.primary_down(),
                input.modifiers.command,
            )
        });
        if let Some(moving) = &mut self.drag {
            if let (true, Some(at)) = (down, pointer) {
                let snap = (self.snap != precise).then_some(self.steps);
                let motion = moving.drag.motion(view, at, snap);
                apply(scene.document, &moving.starts, &moving.drag.gizmo, motion);
                let mut shown = moving.drag.gizmo;
                shown.position += motion.translation;
                shown.draw(view, painter, Some(moving.drag.handle));
                measure(painter, at, shown.mode, motion);
            } else {
                self.drag = None;
                scene.document.seal();
            }
            return true;
        }
        let chosen = scene.document.topmost(scene.selected);
        let starts: Vec<Start> = chosen
            .iter()
            .filter_map(|&id| {
                let transform: Transform = scene.document.get(id, "Transform")?;
                let above = scene.document.parent_place(id);
                let place = above.transform_point3(transform.translation);
                Some(Start {
                    id,
                    transform,
                    place,
                    above,
                })
            })
            .collect();
        let Some(last) = starts.last() else {
            return false;
        };
        let turned = self.local || self.mode == Mode::Scale;
        let gizmo = Gizmo {
            mode: self.mode,
            position: last.place,
            axes: if turned {
                (turn_of(&last.above) * last.transform.rotation).normalize()
            } else {
                Quat::IDENTITY
            },
        };
        let over = pointer
            .filter(|_| response.contains_pointer())
            .and_then(|at| gizmo.hover(view, at));
        gizmo.draw(view, painter, over);
        if let (Some(handle), Some(at), true) = (over, pointer, pressed) {
            self.drag = Some(Moving {
                drag: Drag::new(gizmo, handle, at),
                starts,
            });
            return true;
        }
        over.is_some()
    }

    fn outlines(&self, painter: &Painter, view: &View, scene: &Scene) {
        let primary = scene.selected.last();
        for &id in scene.selected.iter().rev().take(MOST_OUTLINES) {
            let Some(entity) = scene.stage.entity(id) else {
                continue;
            };
            let Some(place) = scene.world.get::<GlobalTransform>(entity) else {
                continue;
            };
            let color = if Some(&id) == primary {
                SELECTED
            } else {
                SELECTED.gamma_multiply(0.6)
            };
            let stroke = Stroke::new(1.5, color);
            let bounds = scene.meshes.bounds_of(scene.assets, scene.world, entity);
            if let Some(bounds) = bounds {
                let corners = corners(bounds).map(|corner| place.current.transform_point3(corner));
                cuboid(painter, view, &corners, stroke);
            }
            let (scale, turn, at) = place.current.to_scale_rotation_translation();
            let solid = Stroke::new(1.5, SOLID);
            if let Some(collider) = scene.world.get::<Collider>(entity) {
                let at = at + turn * (collider.offset * scale);
                outline_collider(
                    painter,
                    view,
                    &collider,
                    at,
                    turn,
                    scale.abs(),
                    bounds,
                    solid,
                );
            }
            if let Some(character) = scene.world.get::<Character>(entity) {
                let middle = at + Vec3::Y * character.height * 0.5;
                let size = (character.radius, character.height);
                capsule(painter, view, middle, Quat::IDENTITY, size, solid);
            }
        }
    }

    fn icons(
        &self,
        painter: &Painter,
        view: &View,
        scene: &Scene,
        pointer: Option<Pos2>,
    ) -> Option<Id> {
        let mut found: Option<(f32, Id, Pos2)> = None;
        for &id in scene.document.scene().keys() {
            let Some(entity) = scene.stage.entity(id) else {
                continue;
            };
            let bounds = scene.meshes.bounds_of(scene.assets, scene.world, entity);
            if bounds.is_some() {
                continue;
            }
            let Some(at) = scene
                .world
                .get::<GlobalTransform>(entity)
                .map(|place| Vec3::from(place.current.translation))
            else {
                continue;
            };
            let distance = at.distance(view.camera.position);
            let Some(center) = view.project(at).filter(|_| distance < FARTHEST_ICON) else {
                continue;
            };
            if !self.rect.contains(center) {
                continue;
            }
            let chosen = scene.selected.contains(&id);
            let color = if chosen { SELECTED } else { Color32::WHITE };
            painter.circle(
                center,
                ICON,
                Color32::from_black_alpha(130),
                Stroke::new(1.0, color.gamma_multiply(0.8)),
            );
            let font = FontId::proportional(15.0);
            let symbol = symbol(scene.document, id);
            painter.text(center, Align2::CENTER_CENTER, symbol, font, color);
            if let Some(pointer) = pointer
                && center.distance(pointer) < ICON
                && found.is_none_or(|(nearest, ..)| distance < nearest)
            {
                found = Some((distance, id, center));
            }
        }
        let (_, id, center) = found?;
        painter.text(
            center + vec2(0.0, ICON + 4.0),
            Align2::CENTER_TOP,
            scene.document.name(id),
            FontId::proportional(13.0),
            Color32::WHITE,
        );
        Some(id)
    }
}

fn place_of(scene: &Scene, id: Id) -> Option<Vec3> {
    Some(scene.document.place(id)?.translation.into())
}

fn turn_of(place: &glam::Affine3A) -> Quat {
    place.to_scale_rotation_translation().1
}

pub const SYMBOLS: [(&str, &str); 9] = [
    ("Sun", "☀"),
    ("PointLight", "💡"),
    ("SoundSource", "🔊"),
    ("Music", "🎵"),
    ("Camera", "📷"),
    ("Character", "👤"),
    ("Scripts", "📜"),
    ("Collider", "⬜"),
    ("Transform", "♦"),
];

fn symbol(document: &Document, id: Id) -> &'static str {
    let has = |name: &str| document.component(id, name).is_some();
    let found = SYMBOLS.into_iter().find(|(name, _)| has(name));
    found.map_or("", |(_, symbol)| symbol)
}

fn apply(document: &mut Document, starts: &[Start], gizmo: &Gizmo, motion: Motion) {
    let name = match gizmo.mode {
        Mode::Move => "Move",
        Mode::Rotate => "Rotate",
        Mode::Scale => "Scale",
    };
    document.change(name, Some("gizmo"), |edit| {
        for start in starts {
            let mut transform = start.transform;
            if motion.translation != Vec3::ZERO || motion.rotation != Quat::IDENTITY {
                let offset = motion.rotation * (start.place - gizmo.position);
                let place = gizmo.position + offset + motion.translation;
                let inside = start.above.inverse().transform_point3(place);
                if inside.is_finite() {
                    transform.translation = tidy(inside);
                }
            }
            if motion.rotation != Quat::IDENTITY {
                let above = turn_of(&start.above);
                let turned = above.inverse() * motion.rotation * above * transform.rotation;
                transform.rotation = turned.normalize();
            }
            if motion.scale != Vec3::ONE {
                transform.scale = tidy(transform.scale * motion.scale);
            }
            use narcoleptic_ecs::Reflect;
            edit.set(start.id, "Transform", transform.to_value());
        }
    });
}

fn measure(painter: &Painter, at: Pos2, mode: Mode, motion: Motion) {
    let text = match mode {
        Mode::Move => {
            let [x, y, z] = motion.translation.to_array();
            format!("{x:.2}  {y:.2}  {z:.2} m")
        }
        Mode::Rotate => {
            let (_, angle) = motion.rotation.to_axis_angle();
            format!("{:.1}°", angle.to_degrees())
        }
        Mode::Scale => {
            let [x, y, z] = motion.scale.to_array();
            format!("× {x:.2}  {y:.2}  {z:.2}")
        }
    };
    let font = FontId::proportional(14.0);
    let place = painter.layout_no_wrap(text, font, Color32::WHITE);
    let at = at + vec2(18.0, 14.0);
    let back = Rect::from_min_size(at, place.size()).expand(4.0);
    painter.rect_filled(back, 4.0, Color32::from_black_alpha(170));
    painter.galley(at, place, Color32::WHITE);
}

fn cuboid(painter: &Painter, view: &View, corners: &[Vec3; 8], stroke: Stroke) {
    for start in 0..8_usize {
        for side in [1, 2, 4] {
            if start & side == 0
                && let Some(line) = view.line(corners[start], corners[start | side])
            {
                painter.line_segment(line, stroke);
            }
        }
    }
}

fn arc(
    painter: &Painter,
    view: &View,
    center: Vec3,
    (a, b): (Vec3, Vec3),
    part: std::ops::Range<usize>,
    stroke: Stroke,
) {
    let point = |step: usize| {
        let angle = step as f32 / CIRCLE as f32 * std::f32::consts::TAU;
        center + a * angle.cos() + b * angle.sin()
    };
    for step in part {
        if let Some(line) = view.line(point(step), point(step + 1)) {
            painter.line_segment(line, stroke);
        }
    }
}

fn capsule(
    painter: &Painter,
    view: &View,
    center: Vec3,
    turn: Quat,
    (radius, height): (f32, f32),
    stroke: Stroke,
) {
    let half = (height * 0.5 - radius).max(0.0);
    let [x, y, z] = [Vec3::X, Vec3::Y, Vec3::Z].map(|axis| turn * axis);
    let (top, bottom) = (center + y * half, center - y * half);
    for side in [x, z] {
        arc(
            painter,
            view,
            top,
            (side * radius, y * radius),
            0..CIRCLE / 2,
            stroke,
        );
        arc(
            painter,
            view,
            bottom,
            (side * radius, -y * radius),
            0..CIRCLE / 2,
            stroke,
        );
        for side in [side, -side] {
            if let Some(line) = view.line(top + side * radius, bottom + side * radius) {
                painter.line_segment(line, stroke);
            }
        }
    }
    for end in [top, bottom] {
        arc(
            painter,
            view,
            end,
            (x * radius, z * radius),
            0..CIRCLE,
            stroke,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn outline_collider(
    painter: &Painter,
    view: &View,
    collider: &Collider,
    at: Vec3,
    turn: Quat,
    scale: Vec3,
    bounds: Option<(Vec3, Vec3)>,
    stroke: Stroke,
) {
    match collider.shape {
        ColliderShape::Box(size) => {
            let half = size * scale * 0.5;
            let corners = corners((-half, half)).map(|corner| at + turn * corner);
            cuboid(painter, view, &corners, stroke);
        }
        ColliderShape::Sphere(radius) => {
            let radius = radius * scale.max_element();
            let [x, y, z] = [Vec3::X, Vec3::Y, Vec3::Z].map(|axis| turn * axis * radius);
            for sides in [(x, y), (y, z), (z, x)] {
                arc(painter, view, at, sides, 0..CIRCLE, stroke);
            }
        }
        ColliderShape::Capsule(size) => {
            let radius = size.radius * scale.x.max(scale.z);
            let size = (radius, size.height * scale.y);
            capsule(painter, view, at, turn, size, stroke);
        }
        ColliderShape::Hull | ColliderShape::Mesh => {
            if let Some(bounds) = bounds {
                let corners = corners(bounds).map(|corner| at + turn * (corner * scale));
                cuboid(painter, view, &corners, stroke);
            }
        }
    }
}
