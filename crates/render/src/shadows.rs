use glam::{Mat4, Vec2, Vec3, camera::rh};

use crate::Camera;

pub const CASCADES: usize = 4;
pub const SUN_MAP_SIZE: u32 = 2048;
pub const POINT_MAP_SIZE: u32 = 512;
pub const POINT_SHADOWS: usize = 4;
pub const POINT_NEAR: f32 = 0.05;

const SUN_DISTANCE: f32 = 120.0;
const CLOSE_DETAIL: f32 = 0.8;
const BORDER: f32 = 4.0;
const DEPTH_STEP: f32 = 4.0;

#[derive(Debug, Clone, Copy)]
pub struct Cascade {
    pub view_proj: Mat4,
    pub end: f32,
    pub texel: f32,
}

pub fn sun_cascades(
    camera: &Camera,
    aspect: f32,
    sun_direction: Vec3,
    bounds: (Vec3, Vec3),
) -> [Cascade; CASCADES] {
    let up = if sun_direction.y.abs() > 0.99 {
        Vec3::X
    } else {
        Vec3::Y
    };
    let light_view = rh::view::look_to_mat4(Vec3::ZERO, sun_direction, up);
    let (min, max) = bounds;
    let (scene_far, scene_near) = (0..8)
        .map(|i| {
            let corner = Vec3::new(
                if i & 1 == 0 { min.x } else { max.x },
                if i & 2 == 0 { min.y } else { max.y },
                if i & 4 == 0 { min.z } else { max.z },
            );
            light_view.transform_point3(corner).z
        })
        .fold((f32::MAX, f32::MIN), |(lo, hi), z| (lo.min(z), hi.max(z)));

    let first_end = camera.near.max(1.0);
    let split = |i: usize| {
        let t = i as f32 / CASCADES as f32;
        let logarithmic = first_end * (SUN_DISTANCE / first_end).powf(t);
        let even = first_end + (SUN_DISTANCE - first_end) * t;
        even + (logarithmic - even) * CLOSE_DETAIL
    };
    std::array::from_fn(|i| {
        let start = if i == 0 { camera.near } else { split(i) };
        let end = split(i + 1);
        let spread = camera.half_extent(aspect).length_squared();
        let (distance, radius) = if spread >= (end - start) / (end + start) {
            (end, end * spread.sqrt())
        } else {
            let distance = 0.5 * (end + start) * (1.0 + spread);
            let radius = ((end - distance).powi(2) + end * end * spread).sqrt();
            (distance, radius)
        };
        let size = SUN_MAP_SIZE as f32;
        let half = radius * size / (size - 2.0 * BORDER);
        let texel = 2.0 * half / size;
        let center = light_view.transform_point3(camera.position + camera.direction * distance);
        let snapped = (Vec2::new(center.x, center.y) / texel).floor() * texel;
        let near = ((-scene_near - 0.1) / DEPTH_STEP).floor() * DEPTH_STEP;
        let far = ((-scene_far + 0.1) / DEPTH_STEP).ceil() * DEPTH_STEP;
        let projection = rh::proj::directx::orthographic(
            snapped.x - half,
            snapped.x + half,
            snapped.y - half,
            snapped.y + half,
            far,
            near,
        );
        Cascade {
            view_proj: projection * light_view,
            end,
            texel,
        }
    })
}

pub fn point_faces(position: Vec3) -> [Mat4; 6] {
    let projection = rh::proj::directx::perspective_infinite_reverse(
        std::f32::consts::FRAC_PI_2,
        1.0,
        POINT_NEAR,
    );
    [
        (Vec3::X, Vec3::Y),
        (Vec3::NEG_X, Vec3::Y),
        (Vec3::Y, Vec3::Z),
        (Vec3::NEG_Y, Vec3::NEG_Z),
        (Vec3::NEG_Z, Vec3::Y),
        (Vec3::Z, Vec3::Y),
    ]
    .map(|(forward, up)| projection * rh::view::look_to_mat4(position, forward, up))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cascades_cover_their_slice_of_the_view() {
        let camera = Camera {
            position: Vec3::new(3.0, 2.0, -7.0),
            direction: Vec3::new(0.6, -0.2, 0.5).normalize(),
            up: Vec3::Y,
            fov_y: 1.1,
            near: 0.1,
        };
        let aspect = 16.0 / 9.0;
        let half = camera.half_extent(aspect);
        let (right, up) = camera.axes();
        let bounds = (Vec3::splat(-200.0), Vec3::splat(200.0));
        for sun in [Vec3::new(0.3, -1.0, 0.2).normalize(), Vec3::NEG_Y] {
            let mut start = camera.near;
            for cascade in sun_cascades(&camera, aspect, sun, bounds) {
                assert!(cascade.end > start);
                for distance in [start, cascade.end] {
                    for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                        let ray = camera.direction + right * x * half.x + up * y * half.y;
                        let clip = cascade
                            .view_proj
                            .project_point3(camera.position + ray * distance);
                        assert!(clip.x.abs() < 1.0 && clip.y.abs() < 1.0, "{clip}");
                        assert!((0.0..=1.0).contains(&clip.z), "{clip}");
                    }
                }
                let depth = |p| cascade.view_proj.project_point3(p).z;
                assert!(depth(-sun) > depth(sun));
                start = cascade.end;
            }
        }
    }
}
