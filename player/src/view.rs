use glam::Vec3;
use narcoleptic_assets::Assets;
use narcoleptic_ecs::World;
use narcoleptic_runtime::FlyCamera;
use narcoleptic_scene::{Camera, GlobalTransform, MeshRenderer};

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
