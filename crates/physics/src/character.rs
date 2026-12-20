use glam::Vec3;
use narcoleptic_ecs::Component;
use rapier3d::{
    control::{CharacterAutostep, CharacterLength, KinematicCharacterController},
    math::Pose,
    parry::query::ShapeCastOptions,
    pipeline::QueryFilter,
    prelude::{PhysicsWorld, RigidBodyHandle, SharedShape},
};

use crate::math::{from_rapier, to_rapier};

const GAP: f32 = 0.02;
const EYES_BELOW_TOP: f32 = 0.12;

#[derive(Debug, Clone, PartialEq, Component)]
pub struct Character {
    pub height: f32,
    pub radius: f32,
    pub walk_speed: f32,
    pub run_speed: f32,
    pub acceleration: f32,
    pub air_acceleration: f32,
    pub jump_height: f32,
    pub step_height: f32,
    pub max_slope: f32,
    pub mass: f32,
}

impl Default for Character {
    fn default() -> Self {
        Self {
            height: 1.8,
            radius: 0.35,
            walk_speed: 4.0,
            run_speed: 7.0,
            acceleration: 50.0,
            air_acceleration: 12.0,
            jump_height: 1.1,
            step_height: 0.35,
            max_slope: 46.0,
            mass: 80.0,
        }
    }
}

impl Character {
    pub fn eye_height(&self) -> f32 {
        self.height - EYES_BELOW_TOP
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Component)]
pub struct CharacterInput {
    pub direction: Vec3,
    pub run: bool,
    pub jump: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Paused;

impl Component for Paused {}

#[derive(Debug, Clone, Copy, Default, PartialEq, Component)]
pub struct CharacterMotion {
    pub velocity: Vec3,
    pub grounded: bool,
}

pub(crate) struct Walker {
    pub body: RigidBodyHandle,
    pub shape: SharedShape,
    pub comfort: SharedShape,
    pub settings: Character,
}

impl Walker {
    pub fn new(body: RigidBodyHandle, settings: Character) -> Self {
        Self {
            body,
            shape: Self::capsule(&settings, 0.0),
            comfort: Self::capsule(&settings, GAP),
            settings,
        }
    }

    pub fn capsule(settings: &Character, extra: f32) -> SharedShape {
        let radius = settings.radius.max(0.01);
        SharedShape::capsule_y((settings.height * 0.5 - radius).max(0.0), radius + extra)
    }

    pub fn middle(settings: &Character) -> f32 {
        (settings.height * 0.5).max(settings.radius) + GAP
    }

    pub fn step(
        &self,
        world: &mut PhysicsWorld,
        input: &CharacterInput,
        motion: &mut CharacterMotion,
        dt: f32,
    ) -> Vec3 {
        let settings = &self.settings;
        let speed = if input.run {
            settings.run_speed
        } else {
            settings.walk_speed
        };
        let wanted = input.direction.with_y(0.0).clamp_length_max(1.0) * speed;
        let acceleration = if motion.grounded {
            settings.acceleration
        } else {
            settings.air_acceleration
        };
        let walking = motion.velocity.with_y(0.0);
        let walking = walking + (wanted - walking).clamp_length_max(acceleration * dt);

        let gravity = -from_rapier(world.gravity).y;
        let (climb, mut rising) = if motion.grounded && !input.jump {
            (0.0, 0.0)
        } else {
            let rising = if motion.grounded {
                (2.0 * gravity * settings.jump_height).sqrt()
            } else {
                motion.velocity.y
            };
            let climb = rising * dt - 0.5 * gravity * dt * dt;
            (climb, rising - gravity * dt)
        };

        let controller = KinematicCharacterController {
            offset: CharacterLength::Absolute(GAP),
            autostep: Some(CharacterAutostep {
                max_height: CharacterLength::Absolute(settings.step_height),
                min_width: CharacterLength::Absolute(settings.radius * 0.5),
                include_dynamic_bodies: false,
            }),
            max_slope_climb_angle: settings.max_slope.to_radians(),
            min_slope_slide_angle: settings.max_slope.to_radians(),
            snap_to_ground: (climb <= 0.0)
                .then_some(CharacterLength::Absolute(settings.step_height)),
            ..Default::default()
        };
        let filter = QueryFilter::default()
            .exclude_rigid_body(self.body)
            .exclude_sensors();
        let mut place = *world.bodies[self.body].position();
        let restore_gap = KinematicCharacterController {
            offset: CharacterLength::Absolute(1e-4),
            snap_to_ground: None,
            ..Default::default()
        };
        let pushed_out = restore_gap
            .move_shape(
                dt,
                &world.query_pipeline_with_filter(filter),
                &*self.comfort,
                &place,
                to_rapier(Vec3::ZERO),
                |_| {},
            )
            .translation;
        place.translation += pushed_out;
        let carried = if motion.grounded {
            self.carried(world, &place, filter)
        } else {
            Vec3::ZERO
        };
        let desired = to_rapier(walking * dt + Vec3::Y * climb + carried);
        let mut collisions = Vec::new();
        let movement = controller.move_shape(
            dt,
            &world.query_pipeline_with_filter(filter),
            &*self.shape,
            &place,
            desired,
            |collision| collisions.push(collision),
        );
        let mut queries = world.broad_phase.as_query_pipeline_mut(
            world.narrow_phase.query_dispatcher(),
            &mut world.bodies,
            &mut world.colliders,
            filter,
        );
        controller.solve_character_collision_impulses(
            dt,
            &mut queries,
            &*self.shape,
            settings.mass,
            &collisions,
        );

        let moved = from_rapier(movement.translation);
        let hit_ceiling = climb > 0.0 && moved.y < climb * 0.5;
        if hit_ceiling {
            rising = 0.0;
        }
        motion.grounded = movement.grounded && rising <= 0.0;
        motion.velocity = walking + Vec3::Y * if motion.grounded { 0.0 } else { rising };
        moved + from_rapier(pushed_out)
    }

    fn carried(&self, world: &PhysicsWorld, place: &Pose, filter: QueryFilter) -> Vec3 {
        let options = ShapeCastOptions {
            max_time_of_impact: self.settings.step_height,
            ..Default::default()
        };
        let queries = world.query_pipeline_with_filter(filter);
        let down = to_rapier(Vec3::NEG_Y);
        let Some((ground, hit)) = queries.cast_shape(place, down, &*self.shape, options) else {
            return Vec3::ZERO;
        };
        let body = world.colliders[ground].parent();
        let Some(body) = body.and_then(|body| world.bodies.get(body)) else {
            return Vec3::ZERO;
        };
        if !body.is_kinematic() {
            return Vec3::ZERO;
        }
        let point = place.translation + down * hit.time_of_impact;
        let moved = *body.next_position() * body.position().inverse() * point;
        from_rapier(moved - point)
    }
}
