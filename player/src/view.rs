use glam::{EulerRot, Quat, Vec2, Vec3};
use narcoleptic_assets::Assets;
use narcoleptic_ecs::World;
use narcoleptic_physics::angles;
use narcoleptic_runtime::{
    FlyCamera,
    egui::{self, Rect},
};
use narcoleptic_scene::{Camera, CameraView, GlobalTransform, MeshRenderer, PlayerCamera};
use narcoleptic_script::View;

const CAMERA_RADIUS: f32 = 0.2;
const FURTHEST_AIM: f32 = 500.0;
const CLOSEST_AIM: f32 = 0.5;
const PULLS_PER_SECOND: f32 = 6.0;

pub type Look<'a> = &'a dyn Fn(Vec3, Vec3, f32, f32) -> Option<f32>;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Aim {
    pub heading: f32,
    pub yaw: f32,
    pub pitch: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct Eyes {
    pub place: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub stick: Vec2,
    pub pointer: Option<Vec2>,
    pub dt: f32,
}

#[derive(Debug, Default)]
pub struct Rig {
    distance: Option<f32>,
    pointer: Option<Vec2>,
    follows_pointer: bool,
}

pub fn turn(yaw: f32, pitch: f32) -> Quat {
    Quat::from_euler(EulerRot::YXZ, yaw, pitch, 0.0)
}

pub fn ray(view: &View, at: Vec2) -> Vec3 {
    let half = (view.fov_y * 0.5).tan();
    (view.rotation * Vec3::new(at.x * half, at.y * half, -1.0)).normalize()
}

pub fn pointer_place(screen: Rect, at: egui::Pos2) -> Vec2 {
    let way = (at - screen.center()) / (screen.height() * 0.5).max(1.0);
    Vec2::new(way.x, -way.y)
}

impl Rig {
    pub fn view(
        &mut self,
        camera: &PlayerCamera,
        eyes: &Eyes,
        last: Aim,
        look: Look,
    ) -> (View, Aim) {
        let (rotation, position) = match camera.view {
            CameraView::FirstPerson => (turn(eyes.yaw, eyes.pitch), eyes.place),
            CameraView::ThirdPerson => self.behind(camera, eyes, look),
            CameraView::TopDown | CameraView::Side => {
                let (yaw, pitch) = fixed_angles(camera);
                let rotation = turn(yaw, pitch);
                let middle = eyes.place + Quat::from_rotation_y(yaw) * camera.offset;
                (rotation, middle - rotation * Vec3::NEG_Z * camera.distance)
            }
        };
        let view = View {
            position,
            rotation,
            fov_y: camera.fov_y.clamp(0.05, 3.0),
        };
        let aim = match camera.view {
            CameraView::FirstPerson => Aim {
                heading: eyes.yaw,
                yaw: eyes.yaw,
                pitch: eyes.pitch,
            },
            CameraView::ThirdPerson => aim_at_crosshair(&view, eyes, look),
            CameraView::TopDown | CameraView::Side => self.aim_on_plane(camera, &view, eyes, last),
        };
        (view, aim)
    }

    fn behind(&mut self, camera: &PlayerCamera, eyes: &Eyes, look: Look) -> (Quat, Vec3) {
        let rotation = turn(eyes.yaw, eyes.pitch);
        let aside = Quat::from_rotation_y(eyes.yaw) * camera.offset;
        let side = look(eyes.place, aside, aside.length(), CAMERA_RADIUS);
        let pivot = eyes.place + aside.normalize_or_zero() * side.unwrap_or(aside.length());
        let back = rotation * Vec3::Z;
        let wanted = camera.distance.max(0.0);
        let free = look(pivot, back, wanted, CAMERA_RADIUS).unwrap_or(wanted);
        let before = self.distance.unwrap_or(free);
        let ease = 1.0 - (-PULLS_PER_SECOND * eyes.dt).exp();
        let distance = free.min(before + (free - before) * ease);
        self.distance = Some(distance);
        (rotation, pivot + back * distance)
    }

    fn aim_on_plane(&mut self, camera: &PlayerCamera, view: &View, eyes: &Eyes, last: Aim) -> Aim {
        let heading = camera.yaw.to_radians();
        let turned = Quat::from_rotation_y(heading);
        if eyes.pointer.is_some() && eyes.pointer != self.pointer {
            self.follows_pointer = true;
        }
        self.pointer = eyes.pointer;
        let side = camera.view == CameraView::Side;
        let direction = if eyes.stick.length() > 0.3 {
            self.follows_pointer = false;
            Some(if side {
                turned * eyes.stick.extend(0.0)
            } else {
                turned * Vec3::new(eyes.stick.x, 0.0, -eyes.stick.y)
            })
        } else {
            eyes.pointer
                .filter(|_| self.follows_pointer)
                .and_then(|at| {
                    let normal = if side { turned * Vec3::Z } else { Vec3::Y };
                    let ray = ray(view, at);
                    let distance = normal.dot(eyes.place - view.position) / normal.dot(ray);
                    let point = view.position + ray * distance;
                    (distance.is_finite() && distance > 0.0).then(|| point - eyes.place)
                })
        };
        let found = direction.filter(|way| way.length() > 0.05).and_then(angles);
        let (yaw, pitch) = found.unwrap_or((last.yaw, last.pitch));
        Aim {
            heading,
            yaw,
            pitch,
        }
    }
}

fn fixed_angles(camera: &PlayerCamera) -> (f32, f32) {
    let pitch = match camera.view {
        CameraView::Side => 0.0,
        _ => camera.pitch.clamp(-90.0, 0.0),
    };
    (camera.yaw.to_radians(), pitch.to_radians())
}

fn aim_at_crosshair(view: &View, eyes: &Eyes, look: Look) -> Aim {
    let forward = view.rotation * Vec3::NEG_Z;
    let start = (eyes.place - view.position).dot(forward).max(0.0);
    let from = view.position + forward * start;
    let distance = look(from, forward, FURTHEST_AIM, 0.0).unwrap_or(FURTHEST_AIM);
    let way = from + forward * distance - eyes.place;
    let way = if way.dot(forward) > CLOSEST_AIM {
        way
    } else {
        forward
    };
    let (yaw, pitch) = angles(way).unwrap_or((eyes.yaw, eyes.pitch));
    Aim {
        heading: eyes.yaw,
        yaw,
        pitch,
    }
}

pub fn starting_camera(world: &World, assets: &Assets) -> FlyCamera {
    let mut start = None;
    world.each::<(&Camera, &GlobalTransform)>(|_, (camera, transform)| {
        let direction = transform.current.transform_vector3(Vec3::NEG_Z);
        start.get_or_insert_with(|| {
            let position = transform.current.translation.into();
            FlyCamera::new(position, direction.normalize_or(Vec3::NEG_Z), camera.fov_y)
        });
    });
    start.unwrap_or_else(|| {
        let (min, max) = bounds(world, assets).unwrap_or((Vec3::NEG_ONE, Vec3::ONE));
        let away = Vec3::new(0.6, 0.45, 0.8).normalize();
        let distance = (max - min).length().max(0.1);
        let position = (min + max) * 0.5 + away * distance;
        FlyCamera::new(position, -away, Camera::default().fov_y)
    })
}

fn bounds(world: &World, assets: &Assets) -> Option<(Vec3, Vec3)> {
    let mut bounds: Option<(Vec3, Vec3)> = None;
    world.each::<(&MeshRenderer, &GlobalTransform)>(|_, (renderer, transform)| {
        let model = assets.model(&renderer.file);
        let parts = model
            .iter()
            .flat_map(|model| &model.meshes)
            .filter(|mesh| mesh.name == renderer.mesh)
            .flat_map(|mesh| &mesh.parts);
        for vertex in parts.flat_map(|part| &part.vertices) {
            let point = transform.current.transform_point3(vertex.position);
            let (min, max) = bounds.unwrap_or((point, point));
            bounds = Some((min.min(point), max.max(point)));
        }
    });
    bounds
}

#[cfg(test)]
mod tests {
    use narcoleptic_runtime::egui::{pos2, vec2};

    use super::*;

    fn eyes() -> Eyes {
        Eyes {
            place: Vec3::Y * 1.7,
            yaw: 0.0,
            pitch: 0.0,
            stick: Vec2::ZERO,
            pointer: None,
            dt: 1.0 / 60.0,
        }
    }

    fn camera(view: CameraView) -> PlayerCamera {
        PlayerCamera {
            view,
            offset: Vec3::ZERO,
            distance: 5.0,
            ..Default::default()
        }
    }

    fn nothing(_: Vec3, _: Vec3, _: f32, _: f32) -> Option<f32> {
        None
    }

    fn near(a: Vec3, b: Vec3) -> bool {
        a.distance(b) < 1e-3
    }

    #[test]
    fn third_person_stays_in_front_of_walls_and_aims_at_the_crosshair() {
        let mut rig = Rig::default();
        let mut camera = camera(CameraView::ThirdPerson);
        let (view, aim) = rig.view(&camera, &eyes(), Aim::default(), &nothing);
        assert!(near(view.position, Vec3::new(0.0, 1.7, 5.0)));
        assert!(aim.yaw.abs() < 1e-4 && aim.pitch.abs() < 1e-4);

        let wall = |_: Vec3, way: Vec3, _: f32, _: f32| (way.z > 0.5).then_some(1.0);
        let (view, _) = rig.view(&camera, &eyes(), aim, &wall);
        assert!(near(view.position, Vec3::new(0.0, 1.7, 1.0)), "at once");
        let (view, _) = rig.view(&camera, &eyes(), aim, &nothing);
        assert!(
            view.position.z > 1.0 && view.position.z < 2.0,
            "slowly back"
        );

        camera.offset = Vec3::X;
        let target = |_: Vec3, way: Vec3, _: f32, _: f32| (way.z < -0.5).then_some(4.0);
        let (view, aim) = Rig::default().view(&camera, &eyes(), aim, &target);
        assert!(near(view.position, Vec3::new(1.0, 1.7, 5.0)));
        let hit = eyes().place + turn(aim.yaw, aim.pitch) * Vec3::NEG_Z * 17.0_f32.sqrt();
        assert!(near(hit, Vec3::new(1.0, 1.7, -4.0)), "{hit}");
    }

    #[test]
    fn top_down_aims_at_the_pointer_or_with_the_stick() {
        let mut rig = Rig::default();
        let mut camera = camera(CameraView::TopDown);
        camera.pitch = -90.0;
        camera.yaw = 90.0;
        let mut eyes = eyes();
        let screen = Rect::from_min_size(pos2(100.0, 0.0), vec2(800.0, 600.0));
        eyes.pointer = Some(pointer_place(screen, pos2(500.0, 0.0)));
        assert_eq!(eyes.pointer, Some(Vec2::Y));
        let (view, aim) = rig.view(&camera, &eyes, Aim::default(), &nothing);
        assert!(near(view.position, Vec3::Y * 6.7));
        assert!(near(view.rotation * Vec3::Y, Vec3::NEG_X), "up is ahead");
        assert!(near(turn(aim.yaw, aim.pitch) * Vec3::NEG_Z, Vec3::NEG_X));

        eyes.stick = Vec2::X;
        let (_, aim) = rig.view(&camera, &eyes, aim, &nothing);
        let right = turn(aim.yaw, aim.pitch) * Vec3::NEG_Z;
        assert!(near(right, Vec3::NEG_Z), "{right}");
        eyes.stick = Vec2::ZERO;
        let (_, kept) = rig.view(&camera, &eyes, aim, &nothing);
        assert_eq!(kept, aim, "a resting pointer does not take over");
    }

    #[test]
    fn side_view_aims_up_and_down() {
        let mut eyes = eyes();
        eyes.pointer = Some(Vec2::new(0.0, 0.5));
        let camera = camera(CameraView::Side);
        let (view, aim) = Rig::default().view(&camera, &eyes, Aim::default(), &nothing);
        assert!(near(view.position, Vec3::new(0.0, 1.7, 5.0)));
        assert!(near(turn(aim.yaw, aim.pitch) * Vec3::NEG_Z, Vec3::Y));
    }
}
