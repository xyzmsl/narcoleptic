use glam::{Affine3A, Quat, Vec3};
use rapier3d::math::{Pose, Rotation, Vector};

pub fn to_rapier(v: Vec3) -> Vector {
    Vector::from_array(v.to_array())
}

pub fn from_rapier(v: Vector) -> Vec3 {
    Vec3::from_array(v.to_array())
}

pub fn pose(translation: Vec3, rotation: Quat) -> Pose {
    Pose::from_parts(
        to_rapier(translation),
        Rotation::from_array(rotation.to_array()),
    )
}

pub fn pose_to_affine(pose: &Pose) -> Affine3A {
    Affine3A::from_rotation_translation(rotation(pose), from_rapier(pose.translation))
}

pub fn rotation(pose: &Pose) -> Quat {
    Quat::from_array(pose.rotation.to_array())
}

pub fn split(transform: &Affine3A) -> (Pose, Vec3) {
    let (scale, rotation, translation) = transform.to_scale_rotation_translation();
    (pose(translation, rotation.normalize()), scale)
}
