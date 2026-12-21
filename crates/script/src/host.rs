use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    time::SystemTime,
};

use glam::{Quat, Vec3};
use narcoleptic_assets::Assets;
use narcoleptic_ecs::{ComponentInfo, Entity, Registry, World};
use narcoleptic_physics::{Body, History, Past, Physics, PlayerIntent, SEEN_STEPS};

use crate::{
    language::Language,
    note::Note,
    problem::{Result, problem},
    ui::Panel,
    var::Var,
};

const LONGEST_REWIND: f64 = 30.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Server,
    Client,
    Movement,
}

impl Side {
    pub fn of(file: &str) -> Self {
        let name = file.rsplit_once('.').map_or(file, |(name, _)| name);
        if name.ends_with(".client") {
            Self::Client
        } else if name.ends_with(".move") {
            Self::Movement
        } else {
            Self::Server
        }
    }
}

pub type Key = (Entity, Rc<str>);

#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub entity: Entity,
    pub name: String,
    pub data: Note,
    pub player: Option<Entity>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub position: Vec3,
    pub rotation: Quat,
    pub fov_y: f32,
}

impl Default for View {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            fov_y: 0.9,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sound {
    pub file: String,
    pub position: Vec3,
    pub volume: f32,
}

pub type Stamp = Option<(SystemTime, u64)>;

pub struct Host {
    pub side: Side,
    pub registry: Registry,
    pub assets: Rc<Assets>,
    pub world: RefCell<World>,
    pub players: RefCell<Vec<Entity>>,
    pub created: RefCell<BTreeSet<Entity>>,
    pub time: Cell<f64>,
    pub sounds: RefCell<Vec<Sound>>,
    pub screen: RefCell<BTreeMap<String, (Option<Key>, String)>>,
    pub panels: RefCell<BTreeMap<String, Panel>>,
    pub running: RefCell<Option<Key>>,
    pub input: RefCell<PlayerIntent>,
    pub inputs: RefCell<BTreeMap<Entity, PlayerIntent>>,
    pub aim: Cell<Option<(f32, f32)>>,
    pub messages: RefCell<Vec<Message>>,
    pub physics: RefCell<Option<Rc<RefCell<Physics>>>>,
    pub history: RefCell<Option<Rc<RefCell<History>>>>,
    pub tick: Cell<u32>,
    pub stale: Cell<bool>,
    pub mover: Cell<Entity>,
    pub gravity: Cell<f32>,
    pub dt: Cell<f32>,
    pub alpha: Cell<Option<f32>>,
    pub view: Cell<View>,
    pub new_view: Cell<Option<View>>,
    pub scene: RefCell<String>,
    pub level: RefCell<Option<String>>,
    pub quits: Cell<bool>,
    pub saves: RefCell<Option<PathBuf>>,
    pub files: RefCell<BTreeMap<String, (Language, Stamp)>>,
    pub memory: RefCell<BTreeMap<String, Var>>,
    pub language: Cell<Language>,
    pub body: RefCell<Body>,
}

impl Host {
    pub fn new(side: Side, registry: Registry, assets: Rc<Assets>) -> Self {
        Self {
            side,
            registry,
            assets,
            world: RefCell::default(),
            players: RefCell::default(),
            created: RefCell::default(),
            time: Cell::default(),
            sounds: RefCell::default(),
            screen: RefCell::default(),
            panels: RefCell::default(),
            running: RefCell::default(),
            input: RefCell::default(),
            inputs: RefCell::default(),
            aim: Cell::default(),
            messages: RefCell::default(),
            physics: RefCell::default(),
            history: RefCell::default(),
            tick: Cell::default(),
            stale: Cell::new(true),
            mover: Cell::new(Entity::NONE),
            gravity: Cell::new(9.81),
            dt: Cell::new(1.0 / 60.0),
            alpha: Cell::default(),
            view: Cell::default(),
            new_view: Cell::default(),
            scene: RefCell::default(),
            level: RefCell::default(),
            quits: Cell::default(),
            saves: RefCell::default(),
            files: RefCell::default(),
            memory: RefCell::default(),
            language: Cell::default(),
            body: RefCell::default(),
        }
    }

    pub fn physics(&self) -> Result<Rc<RefCell<Physics>>> {
        let physics = self.physics.borrow().clone();
        let physics = physics.ok_or_else(|| problem("there is no physics here"))?;
        if self.side == Side::Client && self.stale.replace(false) {
            physics
                .borrow_mut()
                .follow(&mut self.world.borrow_mut(), &self.assets);
        }
        Ok(physics)
    }

    pub fn seen_by(&self, player: Entity) -> Option<Past> {
        let history = self.history.borrow().clone()?;
        let seen = self.inputs.borrow().get(&player)?.input.seen;
        let now = f64::from(self.tick.get());
        let seen = (f64::from(seen) / f64::from(SEEN_STEPS)).clamp(now - LONGEST_REWIND, now);
        history.borrow().at(seen)
    }

    pub fn component(&self, name: &str) -> Result<ComponentInfo> {
        self.registry
            .get(name)
            .copied()
            .ok_or_else(|| problem(format!("there is no component called {name}")))
    }

    pub fn check(&self, entity: Entity) -> Result<()> {
        if self.world.borrow().contains(entity) {
            Ok(())
        } else {
            Err(problem("this entity is gone"))
        }
    }

    pub fn check_change(&self, entity: Entity) -> Result<()> {
        self.check(entity)?;
        if self.side == Side::Movement {
            return Err(problem(
                "movement scripts can't change the world, only self.velocity, self.rotation and \
                 self.state",
            ));
        }
        if self.side == Side::Client && !self.created.borrow().contains(&entity) {
            return Err(problem(
                "this entity belongs to the server. Client scripts can only change what they created",
            ));
        }
        Ok(())
    }

    pub fn watch_file(&self, file: &str) -> Result<PathBuf> {
        let path = self
            .assets
            .path(file)
            .map_err(|error| problem(error.to_string()))?;
        self.files.borrow_mut().insert(
            file.to_owned(),
            (self.language.get().engine(), stamp(&path)),
        );
        Ok(path)
    }

    pub fn read_file(&self, file: &str) -> Result<String> {
        let path = self.watch_file(file)?;
        fs::read_to_string(&path)
            .map_err(|error| problem(format!("could not read {file}: {error}")))
    }

    pub fn is_there(&self, entity: Entity) -> bool {
        self.world.borrow().contains(entity)
    }

    pub fn from_note(&self, note: &Note) -> Var {
        Var::from_note(note, &|entity| self.is_there(entity))
    }

    pub fn changed(&self) -> BTreeSet<Language> {
        let files = self.files.borrow();
        let changed = files.iter().filter(|(file, (_, known))| {
            let now = self.assets.path(file).ok().and_then(|path| stamp(&path));
            now != *known
        });
        changed.map(|(_, (language, _))| *language).collect()
    }

    pub fn forget_files(&self, of: &BTreeSet<Language>) {
        self.files
            .borrow_mut()
            .retain(|_, (language, _)| !of.contains(language));
    }
}

fn stamp(path: &Path) -> Stamp {
    let details = fs::metadata(path).ok()?;
    Some((details.modified().ok()?, details.len()))
}
