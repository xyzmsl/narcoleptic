use std::f32::consts::FRAC_PI_2;

use glam::Vec3;
use narcoleptic_render::Camera;

use crate::{Controls, Input};

pub const STEEPEST_PITCH: f32 = FRAC_PI_2 - 0.01;
const FASTER: f32 = 4.0;

#[derive(Debug, Clone)]
pub struct FlyCamera {
    pub position: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub speed: f32,
    pub fov_y: f32,
}

impl FlyCamera {
    pub fn new(position: Vec3, direction: Vec3, fov_y: f32) -> Self {
        Self {
            position,
            yaw: (-direction.x).atan2(-direction.z),
            pitch: direction.y.clamp(-1.0, 1.0).asin(),
            speed: 4.0,
            fov_y,
        }
    }

    pub fn direction(&self) -> Vec3 {
        Vec3::new(
            -self.yaw.sin() * self.pitch.cos(),
            self.pitch.sin(),
            -self.yaw.cos() * self.pitch.cos(),
        )
    }

    pub fn camera(&self) -> Camera {
        Camera {
            position: self.position,
            direction: self.direction(),
            up: Vec3::Y,
            fov_y: self.fov_y,
            near: 0.05,
        }
    }

    pub fn update(&mut self, dt: f32, input: &Input, controls: &Controls) {
        let turn = controls.look(input, dt);
        self.yaw -= turn.x;
        self.pitch = (self.pitch + turn.y).clamp(-STEEPEST_PITCH, STEEPEST_PITCH);
        self.speed = (self.speed * 1.2_f32.powf(input.scroll())).clamp(0.1, 200.0);

        let forward = self.direction();
        let right = forward.cross(Vec3::Y).normalize();
        let held = |action| f32::from(u8::from(controls.held(input, action)));
        let wanted = controls.stick(input, "move");
        let movement =
            forward * wanted.y + right * wanted.x + Vec3::Y * (held("up") - held("down"));
        let boost = 1.0 + (FASTER - 1.0) * held("run");
        self.position += movement.clamp_length_max(1.0) * self.speed * boost * dt;
    }
}

#[cfg(test)]
mod tests {
    use glam::Vec2;

    use super::*;
    use crate::{KeyCode, controls::tests::EXAMPLE};

    fn close(a: Vec3, b: Vec3) -> bool {
        a.distance(b) < 1e-4
    }

    #[test]
    fn keeps_the_direction_it_was_given() {
        for direction in [
            Vec3::X,
            Vec3::NEG_Z,
            Vec3::new(-0.3, 0.5, 0.8).normalize(),
            Vec3::new(0.7, -0.6, -0.2).normalize(),
        ] {
            let camera = FlyCamera::new(Vec3::ZERO, direction, 1.0);
            assert!(close(camera.direction(), direction), "{direction}");
        }
    }

    #[test]
    fn moves_relative_to_where_it_looks() {
        let controls = Controls::parse(EXAMPLE).unwrap();
        let mut camera = FlyCamera::new(Vec3::ZERO, Vec3::X, 1.0);
        let mut input = Input::default();
        for (key, expected) in [
            (KeyCode::KeyW, Vec3::X),
            (KeyCode::KeyD, Vec3::Z),
            (KeyCode::KeyE, Vec3::Y),
        ] {
            input.set_key(key, true);
            camera.position = Vec3::ZERO;
            camera.update(0.5, &input, &controls);
            assert!(close(camera.position, expected * 2.0), "{key:?}");
            input.release_all();
        }
    }

    #[test]
    fn looks_where_the_mouse_goes() {
        let controls = Controls::parse(EXAMPLE).unwrap();
        let mut camera = FlyCamera::new(Vec3::ZERO, Vec3::NEG_Z, 1.0);
        let mut input = Input::default();
        input.set_mouse_captured(true);
        input.add_motion(Vec2::new(50.0, -50.0));
        camera.update(0.0, &input, &controls);
        assert!(camera.direction().x > 0.1, "moving right looks right");
        assert!(camera.direction().y > 0.1, "moving up looks up");
        input.add_motion(Vec2::new(0.0, -1e6));
        camera.update(0.0, &input, &controls);
        assert!(camera.pitch < FRAC_PI_2);
    }
}
