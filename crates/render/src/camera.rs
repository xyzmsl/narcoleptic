use glam::{Mat4, Vec2, Vec3, camera::rh};

#[derive(Debug, Clone, Copy)]
pub struct Camera {
    pub position: Vec3,
    pub direction: Vec3,
    pub up: Vec3,
    pub fov_y: f32,
    pub near: f32,
}

impl Camera {
    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        rh::proj::directx::perspective_infinite_reverse(self.fov_y, aspect, self.near)
            * rh::view::look_to_mat4(self.position, self.direction, self.up_hint())
    }

    pub fn axes(&self) -> (Vec3, Vec3) {
        let right = self.direction.cross(self.up_hint()).normalize();
        (right, right.cross(self.direction))
    }

    pub fn half_extent(&self, aspect: f32) -> Vec2 {
        let half_height = (self.fov_y * 0.5).tan();
        Vec2::new(half_height * aspect, half_height)
    }

    fn up_hint(&self) -> Vec3 {
        if self.direction.dot(self.up).abs() < 0.9999 * self.up.length() {
            self.up
        } else if self.direction.y.abs() > 0.9999 {
            Vec3::NEG_Z
        } else {
            Vec3::Y
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_is_reverse_z_with_y_up() {
        let camera = Camera {
            position: Vec3::ZERO,
            direction: Vec3::NEG_Z,
            up: Vec3::Y,
            fov_y: 1.0,
            near: 0.1,
        };
        let project = |p: Vec3| camera.view_proj(1.0).project_point3(p);
        assert!((project(Vec3::new(0.0, 0.0, -0.1)).z - 1.0).abs() < 1e-5);
        assert!(project(Vec3::new(0.0, 0.0, -1000.0)).z < 0.001);
        assert!(project(Vec3::new(0.0, 1.0, -5.0)).y > 0.0);
        assert!(project(Vec3::new(1.0, 0.0, -5.0)).x > 0.0);
        assert_eq!(camera.axes(), (Vec3::X, Vec3::Y));
    }
}
