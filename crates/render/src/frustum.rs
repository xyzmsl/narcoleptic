use glam::{Mat4, Vec3, Vec4, Vec4Swizzles};

#[derive(Debug, Clone, Copy)]
pub struct Sphere {
    pub center: Vec3,
    pub radius: f32,
}

pub struct Frustum {
    planes: [Vec4; 6],
}

impl Frustum {
    pub fn new(view_proj: &Mat4) -> Self {
        let [x, y, z, w] = [0, 1, 2, 3].map(|i| view_proj.row(i));
        let planes = [w + x, w - x, w + y, w - y, w - z, z].map(|plane| {
            let length = plane.xyz().length();
            if length > 1e-6 {
                plane / length
            } else {
                Vec4::ZERO
            }
        });
        Self { planes }
    }

    pub fn sees(&self, sphere: &Sphere) -> bool {
        self.planes
            .iter()
            .all(|plane| plane.dot(sphere.center.extend(1.0)) >= -sphere.radius)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Camera;

    #[test]
    fn sees_what_is_in_front_only() {
        let camera = Camera {
            position: Vec3::ZERO,
            direction: Vec3::X,
            up: Vec3::Y,
            fov_y: 1.0,
            near: 0.1,
        };
        let frustum = Frustum::new(&camera.view_proj(1.0));
        let sees = |x, y, z, radius| {
            frustum.sees(&Sphere {
                center: Vec3::new(x, y, z),
                radius,
            })
        };
        assert!(sees(5.0, 0.0, 0.0, 1.0));
        assert!(sees(1e6, 0.0, 0.0, 1.0));
        assert!(!sees(-5.0, 0.0, 0.0, 1.0));
        assert!(!sees(5.0, 10.0, 0.0, 1.0));
        assert!(!sees(5.0, 0.0, -10.0, 1.0));
        assert!(sees(5.0, 0.0, -10.0, 8.0));
    }
}
