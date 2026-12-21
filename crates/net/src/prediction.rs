use std::{cell::RefCell, collections::VecDeque, rc::Rc};

use glam::Vec3;
use narcoleptic_assets::Assets;
use narcoleptic_ecs::{Entity, World};
use narcoleptic_physics::{Actions, Body, BuiltIn, Movement, Physics, PlayerInput, PlayerIntent};

const MOST_WAITING: usize = 120;
const TELEPORT: f32 = 2.0;
const FADE: f32 = 0.85;
const SHORTEST_STEP: f32 = 0.0005;

pub struct Prediction {
    pub physics: Rc<RefCell<Physics>>,
    pub movement: Box<dyn Movement>,
    pub actions: Rc<Actions>,
    inputs: VecDeque<(u32, PlayerInput)>,
    newest: u32,
    base: Option<Body>,
    stale: bool,
    last: Option<Body>,
    offset: Vec3,
    pub correction: f32,
}

impl Prediction {
    pub fn new(gravity: f32) -> Self {
        let mut physics = Physics::follower();
        physics.set_gravity(gravity);
        Self {
            physics: Rc::new(RefCell::new(physics)),
            movement: Box::new(BuiltIn),
            actions: Rc::default(),
            inputs: VecDeque::new(),
            newest: 0,
            base: None,
            stale: true,
            last: None,
            offset: Vec3::ZERO,
            correction: 0.0,
        }
    }

    pub fn add(&mut self, input: PlayerInput) {
        if self.inputs.len() < MOST_WAITING {
            self.newest += 1;
            self.inputs.push_back((self.newest, input));
        }
    }

    pub fn newest(&self) -> u32 {
        self.newest
    }

    pub fn waiting(&self) -> usize {
        self.inputs.len()
    }

    pub fn latest(&self, most: usize) -> impl Iterator<Item = PlayerInput> {
        let skip = self.inputs.len().saturating_sub(most);
        self.inputs.iter().skip(skip).map(|(_, input)| *input)
    }

    pub fn answered(&mut self, input: u32, body: Option<Body>) {
        self.inputs.retain(|(sequence, _)| *sequence > input);
        self.base = body;
        self.stale = true;
    }

    pub fn forget(&mut self) {
        self.base = None;
        self.last = None;
        self.offset = Vec3::ZERO;
    }

    pub fn run(
        &mut self,
        world: &mut World,
        assets: &Assets,
        player: Entity,
        dt: f32,
    ) -> Option<Body> {
        let mut body = self.base.clone()?;
        if self.stale {
            self.stale = false;
            self.physics.borrow_mut().follow(world, assets);
        }
        for (i, (_, input)) in self.inputs.iter().enumerate() {
            if i + 1 == self.inputs.len()
                && let Some(last) = &self.last
            {
                let wrong = last.feet - body.feet;
                self.correction = wrong.length();
                self.offset += wrong;
            }
            let intent =
                PlayerIntent::from_player(self.actions.clone(), *input).watched_by(world, player);
            let steered = self.movement.steer(world, player, &mut body, &intent, dt);
            let mut physics = self.physics.borrow_mut();
            physics.advance(player, &mut body, &intent, steered, dt);
        }
        if self.offset.length() > TELEPORT {
            self.offset = Vec3::ZERO;
        }
        self.offset *= FADE;
        self.last = Some(body.clone());
        Some(self.shifted(body))
    }

    pub fn ahead(
        &mut self,
        world: &mut World,
        player: Entity,
        input: PlayerInput,
        dt: f32,
    ) -> Option<Body> {
        let mut body = self.last.clone()?;
        if dt >= SHORTEST_STEP {
            let intent =
                PlayerIntent::from_player(self.actions.clone(), input).watched_by(world, player);
            let steered = self.movement.steer(world, player, &mut body, &intent, dt);
            let mut physics = self.physics.borrow_mut();
            physics.advance(player, &mut body, &intent, steered, dt);
        }
        Some(self.shifted(body))
    }

    fn shifted(&self, body: Body) -> Body {
        Body {
            feet: body.feet + self.offset,
            ..body
        }
    }
}
