use std::f32::consts::{PI, TAU};

use glam::{Quat, Vec2, Vec3};
use narcoleptic_runtime::egui::{Color32, Painter, Pos2, Shape, Stroke, StrokeKind};

use crate::view::View;

const LENGTH: f32 = 90.0;
const NEAR: f32 = 8.0;
const PLANE: (f32, f32) = (0.25, 0.45);
const INNER: f32 = 0.12;
const RING_STEPS: usize = 64;
const EDGE_ON: f32 = 0.15;
const AXES: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];
const COLORS: [Color32; 3] = [
    Color32::from_rgb(235, 70, 80),
    Color32::from_rgb(110, 200, 60),
    Color32::from_rgb(70, 130, 245),
];
const CHOSEN: Color32 = Color32::from_rgb(255, 215, 70);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Move,
    Rotate,
    Scale,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    Axis(usize),
    Plane(usize),
    Ring(usize),
    Center,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gizmo {
    pub mode: Mode,
    pub position: Vec3,
    pub axes: Quat,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Motion {
    pub const NONE: Self = Self {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Snap {
    pub distance: f32,
    pub angle: f32,
    pub scale: f32,
}

impl Default for Snap {
    fn default() -> Self {
        Self {
            distance: 0.25,
            angle: 15.0,
            scale: 0.1,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Drag {
    pub gizmo: Gizmo,
    pub handle: Handle,
    from: Pos2,
    latest: Motion,
}

impl Gizmo {
    fn axis(&self, i: usize) -> Vec3 {
        self.axes * AXES[i]
    }

    fn size(&self, view: &View) -> f32 {
        view.length_of_point(self.position) * LENGTH
    }

    fn plane_corners(&self, view: &View, i: usize) -> Option<[Pos2; 4]> {
        let size = self.size(view);
        let (a, b) = (self.axis((i + 1) % 3) * size, self.axis((i + 2) % 3) * size);
        let (low, high) = PLANE;
        let corner = |x: f32, y: f32| view.project(self.position + a * x + b * y);
        Some([
            corner(low, low)?,
            corner(high, low)?,
            corner(high, high)?,
            corner(low, high)?,
        ])
    }

    fn ring(&self, view: &View, i: usize) -> Vec<[Pos2; 2]> {
        let size = self.size(view);
        let (a, b) = (self.axis((i + 1) % 3) * size, self.axis((i + 2) % 3) * size);
        let towards = (self.position - view.camera.position).normalize_or(view.camera.direction);
        let face_on = self.axis(i).dot(towards).abs() > 0.98;
        let offset = |step: usize| {
            let angle = step as f32 / RING_STEPS as f32 * TAU;
            a * angle.cos() + b * angle.sin()
        };
        (0..RING_STEPS)
            .map(|step| (offset(step), offset(step + 1)))
            .filter(|(start, _)| face_on || start.dot(towards) < size * 0.05)
            .filter_map(|(start, end)| view.line(self.position + start, self.position + end))
            .collect()
    }

    fn arm(&self, view: &View, i: usize) -> Option<[Pos2; 2]> {
        let arm = self.axis(i) * self.size(view);
        view.line(self.position + arm * INNER, self.position + arm)
    }

    pub fn hover(&self, view: &View, at: Pos2) -> Option<Handle> {
        let center = view.project(self.position)?;
        let mut nearest: Option<(f32, Handle)> = None;
        let mut offer = |distance: f32, handle: Handle| {
            if distance < NEAR && nearest.is_none_or(|(other, _)| distance < other) {
                nearest = Some((distance, handle));
            }
        };
        if self.mode != Mode::Rotate {
            if center.distance(at) < NEAR * 1.2 {
                return Some(Handle::Center);
            }
            for i in 0..3 {
                if let Some([a, b]) = self.arm(view, i)
                    && a.distance(b) > 6.0
                {
                    offer(distance_to_line(at, a, b), Handle::Axis(i));
                }
            }
        }
        if self.mode == Mode::Rotate {
            for i in 0..3 {
                for [a, b] in self.ring(view, i) {
                    offer(distance_to_line(at, a, b), Handle::Ring(i));
                }
            }
        }
        if nearest.is_none() && self.mode == Mode::Move {
            return (0..3)
                .find(|&i| {
                    self.plane_corners(view, i)
                        .is_some_and(|corners| contains(&corners, at))
                })
                .map(Handle::Plane);
        }
        nearest.map(|(_, handle)| handle)
    }

    pub fn draw(&self, view: &View, painter: &Painter, chosen: Option<Handle>) {
        let color = |handle: Handle, i: usize| {
            if chosen == Some(handle) {
                CHOSEN
            } else {
                COLORS[i]
            }
        };
        let Some(center) = view.project(self.position) else {
            return;
        };
        if self.mode == Mode::Rotate {
            for i in 0..3 {
                let stroke = Stroke::new(3.0, color(Handle::Ring(i), i));
                for line in self.ring(view, i) {
                    painter.line_segment(line, stroke);
                }
            }
            return;
        }
        if self.mode == Mode::Move {
            for i in 0..3 {
                if let Some(corners) = self.plane_corners(view, i) {
                    let color = color(Handle::Plane(i), i);
                    painter.add(Shape::convex_polygon(
                        corners.to_vec(),
                        color.gamma_multiply(0.45),
                        Stroke::new(1.0, color),
                    ));
                }
            }
        }
        let depth = |i: &usize| self.axis(*i).dot(view.camera.direction);
        let mut order = [0, 1, 2];
        order.sort_by(|a, b| depth(b).total_cmp(&depth(a)));
        for i in order {
            let Some([start, end]) = self.arm(view, i) else {
                continue;
            };
            let color = color(Handle::Axis(i), i);
            painter.line_segment([start, end], Stroke::new(3.5, color));
            if self.mode == Mode::Move {
                let along = (end - start).normalized();
                let side = along.rot90() * 6.0;
                let tip = vec![end + along * 14.0, end + side, end - side];
                painter.add(Shape::convex_polygon(tip, color, Stroke::NONE));
            } else {
                let square = narcoleptic_runtime::egui::Rect::from_center_size(
                    end,
                    narcoleptic_runtime::egui::Vec2::splat(11.0),
                );
                painter.rect_filled(square, 1.0, color);
            }
        }
        let fill = if chosen == Some(Handle::Center) {
            CHOSEN
        } else {
            Color32::from_gray(225)
        };
        let square = narcoleptic_runtime::egui::Rect::from_center_size(
            center,
            narcoleptic_runtime::egui::Vec2::splat(11.0),
        );
        painter.rect(
            square,
            2.0,
            fill,
            Stroke::new(1.0, Color32::from_black_alpha(160)),
            StrokeKind::Outside,
        );
    }
}

impl Drag {
    pub fn new(gizmo: Gizmo, handle: Handle, from: Pos2) -> Self {
        Self {
            gizmo,
            handle,
            from,
            latest: Motion::NONE,
        }
    }

    pub fn motion(&mut self, view: &View, at: Pos2, snap: Option<Snap>) -> Motion {
        if let Some(motion) = self.follow(view, at, snap) {
            self.latest = motion;
        }
        self.latest
    }

    fn follow(&self, view: &View, at: Pos2, snap: Option<Snap>) -> Option<Motion> {
        let Gizmo {
            mode,
            position,
            axes,
        } = self.gizmo;
        let translation = |offset: Vec3, moves: [bool; 3]| {
            let offset = match snap {
                Some(snap) if axes == Quat::IDENTITY => {
                    let target = round_to(position + offset, snap.distance);
                    select(moves, target - position)
                }
                Some(snap) => {
                    axes * select(moves, round_to(axes.inverse() * offset, snap.distance))
                }
                None => offset,
            };
            Motion {
                translation: offset,
                ..Motion::NONE
            }
        };
        let round_scale = |scale: f32| match snap {
            Some(snap) => ((scale / snap.scale).round() * snap.scale).max(snap.scale),
            None => scale.max(0.001),
        };
        match (mode, self.handle) {
            (Mode::Move, Handle::Axis(i)) => {
                let axis = self.gizmo.axis(i);
                let start = along_axis(view, position, axis, self.from)?;
                let now = along_axis(view, position, axis, at)?;
                let mut moves = [false; 3];
                moves[i] = true;
                Some(translation(axis * (now - start), moves))
            }
            (Mode::Move, Handle::Plane(i)) => {
                let normal = self.gizmo.axis(i);
                let start = view.ray(self.from).plane(position, normal)?;
                let now = view.ray(at).plane(position, normal)?;
                let mut moves = [true; 3];
                moves[i] = false;
                Some(translation(now - start, moves))
            }
            (Mode::Move, Handle::Center) => {
                let normal = view.camera.direction;
                let start = view.ray(self.from).plane(position, normal)?;
                let now = view.ray(at).plane(position, normal)?;
                Some(translation(now - start, [true; 3]))
            }
            (Mode::Rotate, Handle::Ring(i)) => {
                let axis = self.gizmo.axis(i);
                let mut angle = self.turn(view, axis, at)?;
                if let Some(snap) = snap {
                    let step = snap.angle.to_radians();
                    angle = (angle / step).round() * step;
                }
                Some(Motion {
                    rotation: Quat::from_axis_angle(axis, angle),
                    ..Motion::NONE
                })
            }
            (Mode::Scale, Handle::Axis(i)) => {
                let axis = self.gizmo.axis(i);
                let start = along_axis(view, position, axis, self.from)?;
                let now = along_axis(view, position, axis, at)?;
                if start.abs() < 1e-6 {
                    return None;
                }
                let mut scale = Vec3::ONE;
                scale[i] = round_scale(now / start);
                Some(Motion {
                    scale,
                    ..Motion::NONE
                })
            }
            (Mode::Scale, Handle::Center) => {
                let offset = at - self.from;
                let scale = round_scale(((offset.x - offset.y) / 100.0).exp2());
                Some(Motion {
                    scale: Vec3::splat(scale),
                    ..Motion::NONE
                })
            }
            _ => None,
        }
    }

    fn turn(&self, view: &View, axis: Vec3, at: Pos2) -> Option<f32> {
        let position = self.gizmo.position;
        let towards = (position - view.camera.position).normalize_or(view.camera.direction);
        if axis.dot(towards).abs() > EDGE_ON {
            let start = view.ray(self.from).plane(position, axis)? - position;
            let now = view.ray(at).plane(position, axis)? - position;
            let angle = axis.dot(start.cross(now)).atan2(start.dot(now));
            return angle.is_finite().then_some(angle);
        }
        let size = self.gizmo.size(view);
        let tangent = axis.cross(-towards).normalize() * size;
        let front = position - towards * size;
        let [a, b] = [
            view.project(front - tangent * 0.01)?,
            view.project(front + tangent * 0.01)?,
        ];
        let along = (b - a) / 0.02;
        let offset = at - self.from;
        let angle = (offset.x * along.x + offset.y * along.y) / along.length_sq();
        Some(angle.clamp(-PI * 4.0, PI * 4.0))
    }
}

fn round_to(vector: Vec3, step: f32) -> Vec3 {
    (vector / step).round() * step
}

fn select(chosen: [bool; 3], vector: Vec3) -> Vec3 {
    let pick = |i: usize| if chosen[i] { vector[i] } else { 0.0 };
    Vec3::new(pick(0), pick(1), pick(2))
}

fn along_axis(view: &View, position: Vec3, axis: Vec3, at: Pos2) -> Option<f32> {
    let ray = view.ray(at);
    let between = position - ray.origin;
    let parallel = axis.dot(ray.direction);
    let spread = 1.0 - parallel * parallel;
    if spread < 1e-4 {
        return None;
    }
    let along = (parallel * between.dot(ray.direction) - between.dot(axis)) / spread;
    let seen_from = (position + axis * along - ray.origin).dot(view.camera.direction);
    (seen_from > 0.0 && along.abs() < 1e4).then_some(along)
}

fn distance_to_line(at: Pos2, a: Pos2, b: Pos2) -> f32 {
    let [at, a, b] = [at, a, b].map(|p| Vec2::new(p.x, p.y));
    let line = b - a;
    let along = (at - a).dot(line) / line.length_squared().max(1e-6);
    at.distance(a + line * along.clamp(0.0, 1.0))
}

fn contains(corners: &[Pos2; 4], at: Pos2) -> bool {
    let sides = std::array::from_fn::<bool, 4, _>(|i| {
        let (a, b) = (corners[i], corners[(i + 1) % 4]);
        (b - a).rot90().dot(at - a) > 0.0
    });
    sides.iter().all(|&side| side == sides[0])
}

#[cfg(test)]
mod tests {
    use narcoleptic_runtime::{
        Camera,
        egui::{Rect, pos2, vec2},
    };

    use super::*;

    fn view(position: Vec3, target: Vec3) -> View {
        let camera = Camera {
            position,
            direction: (target - position).normalize(),
            up: Vec3::Y,
            fov_y: 0.9,
            near: 0.05,
        };
        View::new(
            camera,
            Rect::from_min_size(pos2(100.0, 50.0), vec2(800.0, 600.0)),
        )
    }

    fn gizmo(mode: Mode) -> Gizmo {
        Gizmo {
            mode,
            position: Vec3::new(1.0, 2.0, 3.0),
            axes: Quat::IDENTITY,
        }
    }

    #[test]
    fn points_and_rays_agree() {
        let view = view(Vec3::new(4.0, 5.0, 9.0), Vec3::ZERO);
        for point in [
            Vec3::ZERO,
            Vec3::new(1.0, -0.5, 2.0),
            Vec3::new(-2.0, 1.0, 0.0),
        ] {
            let ray = view.ray(view.project(point).unwrap());
            let distance = (point - ray.origin).dot(ray.direction);
            assert!(ray.at(distance).distance(point) < 1e-3, "{point}");
        }
        let behind = view.camera.position - view.camera.direction;
        assert_eq!(view.project(behind), None);
    }

    #[test]
    fn dragging_an_arrow_keeps_it_under_the_pointer() {
        let gizmo = gizmo(Mode::Move);
        let view = view(Vec3::new(6.0, 6.0, 12.0), gizmo.position);
        for (i, axis) in AXES.into_iter().enumerate() {
            let size = gizmo.size(&view);
            let from = view.project(gizmo.position + axis * size * 0.8).unwrap();
            assert_eq!(gizmo.hover(&view, from), Some(Handle::Axis(i)));
            let to = view
                .project(gizmo.position + axis * (size * 0.8 + 1.5))
                .unwrap();
            let mut drag = Drag::new(gizmo, Handle::Axis(i), from);
            let moved = drag.motion(&view, to, None).translation;
            assert!(moved.distance(axis * 1.5) < 0.01, "{moved}");
            let snapped = drag.motion(&view, to, Some(Snap::default())).translation;
            assert!(snapped.distance(axis * 1.5) < 1e-5, "{snapped}");
        }
    }

    #[test]
    fn snapping_puts_things_on_the_grid() {
        let mut gizmo = gizmo(Mode::Move);
        gizmo.position = Vec3::new(1.1, 0.0, 0.0);
        let view = view(Vec3::new(1.0, 3.0, 9.0), gizmo.position);
        let from = view.project(gizmo.position).unwrap();
        let to = view.project(gizmo.position + Vec3::X * 0.62).unwrap();
        let mut drag = Drag::new(gizmo, Handle::Axis(0), from);
        let moved = drag.motion(&view, to, Some(Snap::default())).translation;
        assert!((gizmo.position + moved).distance(Vec3::X * 1.75) < 1e-5);
    }

    #[test]
    fn planes_move_in_two_directions() {
        let gizmo = gizmo(Mode::Move);
        let view = view(Vec3::new(6.0, 9.0, 12.0), gizmo.position);
        let middle = Vec3::new(0.35, 0.0, 0.35) * gizmo.size(&view);
        let from = view.project(gizmo.position + middle).unwrap();
        assert_eq!(gizmo.hover(&view, from), Some(Handle::Plane(1)));
        let wanted = Vec3::new(-1.0, 0.0, 2.0);
        let to = view.project(gizmo.position + middle + wanted).unwrap();
        let moved = Drag::new(gizmo, Handle::Plane(1), from).motion(&view, to, None);
        assert!(moved.translation.distance(wanted) < 0.01, "{moved:?}");
    }

    #[test]
    fn rings_turn_with_the_pointer() {
        let gizmo = gizmo(Mode::Rotate);
        let view = view(Vec3::new(4.0, 7.0, 10.0), gizmo.position);
        for (i, axis) in AXES.into_iter().enumerate() {
            let towards = (view.camera.position - gizmo.position).normalize();
            let start = (towards - axis * towards.dot(axis)).normalize() * gizmo.size(&view);
            let from = view.project(gizmo.position + start).unwrap();
            assert_eq!(gizmo.hover(&view, from), Some(Handle::Ring(i)));
            let wanted = Quat::from_axis_angle(axis, 0.6);
            let to = view.project(gizmo.position + wanted * start).unwrap();
            let mut drag = Drag::new(gizmo, Handle::Ring(i), from);
            let turned = drag.motion(&view, to, None).rotation;
            assert!(turned.angle_between(wanted) < 0.01, "{i}");
            let snapped = drag.motion(&view, to, Some(Snap::default())).rotation;
            assert!((snapped.to_axis_angle().1.to_degrees() - 30.0).abs() < 0.01);
        }
    }

    #[test]
    fn rings_seen_from_the_side_still_turn() {
        let gizmo = gizmo(Mode::Rotate);
        let view = view(gizmo.position + Vec3::Z * 8.0, gizmo.position);
        let from = view.project(gizmo.position).unwrap();
        let mut drag = Drag::new(gizmo, Handle::Ring(1), from);
        let turned = drag.motion(&view, from + vec2(LENGTH * 0.5, 0.0), None);
        let (axis, angle) = turned.rotation.to_axis_angle();
        assert!(axis.y > 0.99 && (angle - 0.5).abs() < 0.1, "{axis} {angle}");
    }

    #[test]
    fn scaling_follows_the_handle() {
        let gizmo = gizmo(Mode::Scale);
        let view = view(Vec3::new(6.0, 6.0, 12.0), gizmo.position);
        let size = gizmo.size(&view);
        let from = view.project(gizmo.position + Vec3::X * size).unwrap();
        assert_eq!(gizmo.hover(&view, from), Some(Handle::Axis(0)));
        let to = view.project(gizmo.position + Vec3::X * size * 1.5).unwrap();
        let scaled = Drag::new(gizmo, Handle::Axis(0), from).motion(&view, to, None);
        assert!(scaled.scale.distance(Vec3::new(1.5, 1.0, 1.0)) < 0.01);
        let center = view.project(gizmo.position).unwrap();
        assert_eq!(gizmo.hover(&view, center), Some(Handle::Center));
        let mut drag = Drag::new(gizmo, Handle::Center, center);
        let bigger = drag.motion(&view, center + vec2(100.0, 0.0), None).scale;
        assert!(bigger.distance(Vec3::splat(2.0)) < 0.01);
    }
}
