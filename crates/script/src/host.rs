use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    time::SystemTime,
};

use glam::{Quat, Vec3};
use mlua::{Error, Lua, Result, Table, Value};
use narcoleptic_assets::Assets;
use narcoleptic_ecs::{ComponentInfo, Entity, Registry, World};
use narcoleptic_physics::{History, Past, Physics, PlayerIntent, SEEN_STEPS};

use crate::{api::Handle, note::Note, ui::Panel};

const LONGEST_REWIND: f64 = 30.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Server,
    Client,
    Movement,
}

impl Side {
    pub fn of(file: &str) -> Self {
        if file.ends_with(".client.luau") {
            Self::Client
        } else if file.ends_with(".move.luau") {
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
    pub files: RefCell<BTreeMap<String, Stamp>>,
    pub modules: RefCell<BTreeMap<String, Option<Value>>>,
    pub handles: RefCell<Option<Table>>,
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
            modules: RefCell::default(),
            handles: RefCell::default(),
        }
    }

    pub fn of(lua: &Lua) -> Result<Rc<Self>> {
        lua.app_data_ref::<Rc<Self>>()
            .map(|host| host.clone())
            .ok_or_else(|| Error::runtime("this is not available here"))
    }

    pub fn physics(&self) -> Result<Rc<RefCell<Physics>>> {
        let physics = self.physics.borrow().clone();
        let physics = physics.ok_or_else(|| Error::runtime("there is no physics here"))?;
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
            .ok_or_else(|| Error::runtime(format!("there is no component called {name}")))
    }

    pub fn check(&self, entity: Entity) -> Result<()> {
        if self.world.borrow().contains(entity) {
            Ok(())
        } else {
            Err(Error::runtime("this entity is gone"))
        }
    }

    pub fn check_change(&self, entity: Entity) -> Result<()> {
        self.check(entity)?;
        if self.side == Side::Movement {
            return Err(Error::runtime(
                "movement scripts can't change the world, only self.velocity, self.rotation and \
                 self.state",
            ));
        }
        if self.side == Side::Client && !self.created.borrow().contains(&entity) {
            return Err(Error::runtime(
                "this entity belongs to the server. Client scripts can only change what they created",
            ));
        }
        Ok(())
    }

    pub fn handle(&self, lua: &Lua, entity: Entity) -> Result<Value> {
        if entity == Entity::NONE {
            return Ok(Value::Nil);
        }
        let handles = self.handles.borrow();
        let Some(handles) = &*handles else {
            return Err(Error::runtime("this is not available here"));
        };
        let known: Value = handles.raw_get(entity.index())?;
        if let Value::UserData(data) = &known
            && data.borrow::<Handle>().is_ok_and(|known| known.0 == entity)
        {
            return Ok(known);
        }
        let new = Value::UserData(lua.create_userdata(Handle(entity))?);
        handles.raw_set(entity.index(), new.clone())?;
        Ok(new)
    }

    pub fn run_file(&self, lua: &Lua, file: &str) -> Result<Value> {
        let path = self.assets.path(file).map_err(Error::external)?;
        self.files
            .borrow_mut()
            .insert(file.to_owned(), stamp(&path));
        let text = fs::read_to_string(&path)
            .map_err(|error| Error::runtime(format!("could not read {file}: {error}")))?;
        let environment = lua.create_table()?;
        let inherit = lua.create_table()?;
        inherit.raw_set("__index", lua.globals())?;
        environment.set_metatable(Some(inherit))?;
        lua.load(text)
            .set_name(format!("={file}"))
            .set_environment(environment)
            .eval()
    }

    pub fn require(&self, lua: &Lua, name: &str) -> Result<Value> {
        let file = format!("{}.luau", name.strip_suffix(".luau").unwrap_or(name));
        match self.modules.borrow().get(&file) {
            Some(Some(module)) => return Ok(module.clone()),
            Some(None) => {
                return Err(Error::runtime(format!("{file} requires itself")));
            }
            None => {}
        }
        self.modules.borrow_mut().insert(file.clone(), None);
        let module = self.run_file(lua, &file);
        match &module {
            Ok(value) => self.modules.borrow_mut().insert(file, Some(value.clone())),
            Err(_) => self.modules.borrow_mut().remove(&file).flatten().map(Some),
        };
        module
    }

    pub fn files_changed(&self) -> bool {
        self.files.borrow().iter().any(|(file, known)| {
            let now = self.assets.path(file).ok().and_then(|path| stamp(&path));
            now != *known
        })
    }
}

fn stamp(path: &Path) -> Stamp {
    let details = fs::metadata(path).ok()?;
    Some((details.modified().ok()?, details.len()))
}
