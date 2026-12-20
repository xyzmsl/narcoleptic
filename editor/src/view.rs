use glam::{Mat4, Vec3, Vec4Swizzles};
use narcoleptic_runtime::{
    Camera,
    egui::{Pos2, Rect, pos2},
};

use crate::pick::Ray;

#[derive(Debug, Clone, Copy)]
pub struct View {
    pub camera: Camera,
    pub rect: Rect,
    view_proj: Mat4,
}

impl View {
    pub fn new(camera: Camera, rect: Rect) -> Self {
        Self {
            view_proj: camera.view_proj(rect.aspect_ratio()),
            camera,
            rect,
        }
    }

    pub fn project(&self, point: Vec3) -> Option<Pos2> {
        let clip = self.view_proj * point.extend(1.0);
        if clip.w < self.camera.near {
            return None;
        }
        let place = clip.xy() / clip.w;
        Some(pos2(
            self.rect.left() + (place.x * 0.5 + 0.5) * self.rect.width(),
            self.rect.top() + (0.5 - place.y * 0.5) * self.rect.height(),
        ))
    }

    pub fn line(&self, a: Vec3, b: Vec3) -> Option<[Pos2; 2]> {
        let depth = |point: Vec3| (point - self.camera.position).dot(self.camera.direction);
        let near = self.camera.near * 1.01;
        let (start, end) = (depth(a), depth(b));
        if start < near && end < near {
            return None;
        }
        let cut = a.lerp(b, (near - start) / (end - start));
        let a = if start < near { cut } else { a };
        let b = if end < near { cut } else { b };
        Some([self.project(a)?, self.project(b)?])
    }

    pub fn ray(&self, at: Pos2) -> Ray {
        let half = self.camera.half_extent(self.rect.aspect_ratio());
        let (right, up) = self.camera.axes();
        let x = (at.x - self.rect.center().x) / self.rect.width() * 2.0;
        let y = (self.rect.center().y - at.y) / self.rect.height() * 2.0;
        let direction = self.camera.direction + right * half.x * x + up * half.y * y;
        Ray {
            origin: self.camera.position,
            direction: direction.normalize(),
        }
    }

    pub fn length_of_point(&self, at: Vec3) -> f32 {
        let distance = (at - self.camera.position)
            .dot(self.camera.direction)
            .max(self.camera.near);
        2.0 * distance * (self.camera.fov_y * 0.5).tan() / self.rect.height()
    }
}
