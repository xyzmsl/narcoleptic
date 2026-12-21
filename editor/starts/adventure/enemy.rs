use narcoleptic::*;

const SIGHT: f32 = 10.0;
const REACH: f32 = 1.5;
const HARM: f32 = 12.0;
const PAUSE: f32 = 0.8;
const LOWEST: f32 = -15.0;
const TURNS: [f32; 7] = [0.0, 35.0, -35.0, 70.0, -70.0, 110.0, -110.0];

#[derive(Default)]
pub struct Enemy {
    pause: f32,
    home: Vector,
}

fn find_target(me: Entity) -> Option<Entity> {
    let here = me.position();
    let mut best = None;
    let mut closest = SIGHT;
    for other in world::near(here, SIGHT, Search::all().ignore(me)) {
        let distance = other.position().distance(here);
        if other.data("hero").is_true() && distance < closest {
            best = Some(other);
            closest = distance;
        }
    }
    best
}

fn around(me: Entity, way: Vector, target: Option<Entity>) -> Vector {
    let mut search = Search::all().ignore(me);
    if let Some(target) = target {
        search = search.ignore(target);
    }
    let chest = me.position() + Vector::UP * 0.9;
    for turn in TURNS {
        let next = Rotation::around(Vector::UP, turn) * way;
        let wall = world::cast(chest, next, 1.1, search.clone());
        let ground = world::cast(chest + next * 0.9, -Vector::UP, 5.0, search.clone());
        if ground.is_some() && wall.is_none() {
            return next;
        }
    }
    Vector::ZERO
}

impl Script for Enemy {
    fn start(&mut self, me: Entity) {
        me.set_data("enemy", true);
        me.set_data("health", 4);
        self.home = me.position();
    }

    fn tick(&mut self, me: Entity, dt: f32) {
        let here = me.position();
        if me.data("health").number() <= 0.0 || here.y < LOWEST {
            sound::play("sounds/impact.wav", here, 0.8);
            me.destroy();
            return;
        }
        self.pause -= dt;
        let target = find_target(me);
        let goal = target.map_or(self.home, |target| target.position());
        let mut way = (goal - here).with_y(0.0);
        match target {
            Some(target) if goal.distance(here) < REACH => {
                way = Vector::ZERO;
                if self.pause <= 0.0 {
                    self.pause = PAUSE;
                    target.set_data("health", target.data("health").number() - HARM);
                    sound::play("sounds/land.wav", goal, 1.0);
                }
            }
            _ if way.length() < 0.3 => way = Vector::ZERO,
            _ => way = around(me, way.normalized(), target),
        }
        me.set(CharacterInput {
            direction: way,
            run: target.is_some(),
            ..Default::default()
        });
    }
}
