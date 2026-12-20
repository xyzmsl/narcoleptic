use std::{
    cell::{Ref, RefCell},
    collections::{BTreeMap, BTreeSet, HashSet},
    path::PathBuf,
    rc::Rc,
};

use mlua::{Error, Function, IntoLuaMulti, Lua, Table, Value};
use narcoleptic_assets::Assets;
use narcoleptic_ecs::{Entity, Registry, World};
use narcoleptic_physics::{Body, History, Movement, Physics, PlayerIntent};
use narcoleptic_scene::{Parent, Scripts, despawn_tree};

use crate::{
    api::{self, Rotation},
    convert::{from_vector, vector},
    host::{Host, Key, Message, Side, Sound, View},
    input::InputRef,
    note::{datum_to_script, state_from_script},
    ui::{Kind, Panel, UiChange, UiEvent},
    watchdog::Watchdog,
};

const MEMORY: usize = 64 << 20;
const TICKS_BETWEEN_LOOKS: u32 = 30;
const DEEPEST_FAMILY: usize = 64;
const FASTEST: f32 = 1000.0;
const LARGEST_STATE: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    Start,
    Tick,
    Frame,
    Touched,
    Left,
    Used,
    Message,
    Joined,
    Leaving,
    Move,
    Removed,
}

impl Event {
    const ALL: [Self; 11] = [
        Self::Start,
        Self::Tick,
        Self::Frame,
        Self::Touched,
        Self::Left,
        Self::Used,
        Self::Message,
        Self::Joined,
        Self::Leaving,
        Self::Move,
        Self::Removed,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Tick => "tick",
            Self::Frame => "frame",
            Self::Touched => "touched",
            Self::Left => "left",
            Self::Used => "used",
            Self::Message => "message",
            Self::Joined => "joined",
            Self::Leaving => "leaving",
            Self::Move => "move",
            Self::Removed => "removed",
        }
    }
}

struct Class {
    inherit: Table,
    callbacks: [Option<Function>; Event::ALL.len()],
}

struct Running {
    this: Table,
    started: bool,
    stopped: bool,
}

pub struct ScriptRunner {
    running: BTreeMap<Key, Running>,
    classes: BTreeMap<Rc<str>, Option<Class>>,
    host: Rc<Host>,
    watchdog: Watchdog,
    reported: HashSet<String>,
    problem: Option<String>,
    ticks: u32,
    movement: Option<Table>,
    broken: BTreeSet<Rc<str>>,
    lua: Lua,
}

impl Drop for ScriptRunner {
    fn drop(&mut self) {
        self.host.handles.borrow_mut().take();
        self.host.modules.borrow_mut().clear();
        self.host.panels.borrow_mut().clear();
    }
}

impl ScriptRunner {
    pub fn new(side: Side, registry: Registry, assets: Rc<Assets>) -> Self {
        let lua = Lua::new();
        let host = Rc::new(Host::new(side, registry, assets));
        if side == Side::Client {
            let physics = Rc::new(RefCell::new(Physics::follower()));
            *host.physics.borrow_mut() = Some(physics);
        }
        let movement = api::install(&lua, &host)
            .and_then(|()| lua.set_memory_limit(MEMORY))
            .and_then(|_| api::movement(&lua))
            .expect("a new script environment can always be set up");
        Self {
            running: BTreeMap::new(),
            classes: BTreeMap::new(),
            watchdog: Watchdog::new(&lua),
            host,
            reported: HashSet::new(),
            problem: None,
            ticks: 0,
            movement: (side == Side::Movement).then_some(movement),
            broken: BTreeSet::new(),
            lua,
        }
    }

    pub fn set_players(&mut self, players: impl IntoIterator<Item = Entity>) {
        let mut known = self.host.players.borrow_mut();
        known.clear();
        known.extend(players);
    }

    pub fn set_physics(&mut self, physics: Rc<RefCell<Physics>>) {
        *self.host.physics.borrow_mut() = Some(physics);
    }

    pub fn set_history(&mut self, history: Rc<RefCell<History>>) {
        *self.host.history.borrow_mut() = Some(history);
    }

    pub fn set_gravity(&mut self, gravity: f32) {
        self.host.gravity.set(gravity);
    }

    pub fn set_saves(&mut self, folder: Option<PathBuf>) {
        *self.host.saves.borrow_mut() = folder;
    }

    pub fn set_scene(&mut self, scene: &str) {
        *self.host.scene.borrow_mut() = scene.to_owned();
    }

    pub fn set_net_tick(&mut self, tick: u32) {
        self.host.tick.set(tick);
    }

    pub fn set_inputs(&mut self, inputs: impl IntoIterator<Item = (Entity, PlayerIntent)>) {
        *self.host.inputs.borrow_mut() = inputs.into_iter().collect();
    }

    pub fn set_input(&mut self, input: PlayerIntent) {
        *self.host.input.borrow_mut() = input;
    }

    pub fn take_aim(&mut self) -> Option<(f32, f32)> {
        self.host.aim.take()
    }

    pub fn take_messages(&mut self) -> Vec<Message> {
        self.host.messages.take()
    }

    pub fn take_level(&mut self) -> Option<String> {
        self.host.level.take()
    }

    pub fn wants_to_quit(&self) -> bool {
        self.host.quits.get()
    }

    pub fn panels(&self) -> Ref<'_, BTreeMap<String, Panel>> {
        self.host.panels.borrow()
    }

    pub fn with_physics<T>(
        &mut self,
        world: &mut World,
        read: impl FnOnce(&Physics, &World) -> T,
    ) -> Option<T> {
        let mut result = None;
        self.with(world, |scripts| {
            if let Ok(physics) = scripts.host.physics() {
                let world = scripts.host.world.borrow();
                result = Some(read(&physics.borrow(), &world));
            }
        });
        result
    }

    pub fn take_sounds(&mut self) -> Vec<Sound> {
        self.host.sounds.take()
    }

    pub fn screen(&self) -> Vec<String> {
        let screen = self.host.screen.borrow();
        screen.values().map(|(_, text)| text.clone()).collect()
    }

    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    pub fn memory(&self) -> usize {
        self.lua.used_memory()
    }

    pub fn len(&self) -> usize {
        self.running.len()
    }

    pub fn is_empty(&self) -> bool {
        self.running.is_empty()
    }

    pub fn refresh(&mut self) {
        self.ticks += 1;
        if self.ticks.is_multiple_of(TICKS_BETWEEN_LOOKS) && self.host.files_changed() {
            self.reload();
        }
    }

    pub fn tick(&mut self, world: &mut World, dt: f32) {
        self.with(world, |scripts| {
            scripts.host.dt.set(dt);
            scripts.host.stale.set(true);
            scripts.refresh();
            scripts.sync();
            let keys: Vec<Key> = scripts.running.keys().cloned().collect();
            for key in keys {
                if let Some(Some(_)) = scripts.classes.get(&key.1)
                    && let Some(running) = scripts.running.get_mut(&key)
                    && !running.started
                {
                    running.started = true;
                    scripts.call(&key, Event::Start, ());
                }
                scripts.call(&key, Event::Tick, dt);
            }
            let time = &scripts.host.time;
            time.set(time.get() + f64::from(dt));
        });
    }

    pub fn frame(&mut self, world: &mut World, dt: f32, alpha: f32, view: View) -> Option<View> {
        self.host.view.set(view);
        self.host.new_view.set(None);
        self.host.alpha.set(Some(alpha));
        self.with(world, |scripts| {
            let started = scripts
                .running
                .iter()
                .filter(|(_, running)| running.started);
            let keys: Vec<Key> = started
                .filter(|((_, file), _)| scripts.callback(file, Event::Frame).is_some())
                .map(|(key, _)| key.clone())
                .collect();
            for key in keys {
                scripts.call(&key, Event::Frame, dt);
            }
        });
        self.host.alpha.set(None);
        self.host.new_view.take()
    }

    pub fn message(&mut self, world: &mut World, message: &Message) {
        self.with(world, |scripts| {
            let keys = scripts.listening(message.entity, Event::Message);
            if keys.is_empty() {
                return;
            }
            let arguments = message.data.to_script(&scripts.lua, &scripts.host);
            let player = message.player.unwrap_or(Entity::NONE);
            let player = scripts.host.handle(&scripts.lua, player);
            match arguments.and_then(|data| Ok((message.name.clone(), data, player?))) {
                Ok(arguments) => {
                    for key in keys {
                        scripts.call(&key, Event::Message, arguments.clone());
                    }
                }
                Err(error) => scripts.report("message", &error),
            }
        });
    }

    pub fn player_changed(&mut self, world: &mut World, player: Entity, joined: bool) {
        let event = if joined {
            Event::Joined
        } else {
            Event::Leaving
        };
        self.with(world, |scripts| {
            let Ok(player) = scripts.host.handle(&scripts.lua, player) else {
                return;
            };
            let started = scripts
                .running
                .iter()
                .filter(|(_, running)| running.started);
            let keys: Vec<Key> = started.map(|(key, _)| key.clone()).collect();
            for key in keys {
                scripts.call(&key, event, player.clone());
            }
        });
    }

    pub fn ui_event(&mut self, world: &mut World, event: &UiEvent) {
        let call = {
            let panels = self.host.panels.borrow();
            let Some(panel) = panels.get(&event.panel) else {
                return;
            };
            let found = match event.change {
                UiChange::Cancelled => panel.cancelled.clone(),
                UiChange::Clicked => match panel.element.find(&event.path).map(|e| &e.kind) {
                    Some(Kind::Button(clicked)) => Some(clicked.clone()),
                    _ => None,
                },
                UiChange::Moved(_) => match panel.element.find(&event.path).map(|e| &e.kind) {
                    Some(Kind::Slider(_, changed)) => Some(changed.clone()),
                    _ => None,
                },
            };
            let Some(call) = found else { return };
            (call, panel.owner.clone())
        };
        let value = match event.change {
            UiChange::Moved(value) => Some(value),
            _ => None,
        };
        self.with(world, |scripts| {
            let (call, owner) = call;
            *scripts.host.running.borrow_mut() = owner;
            let (result, _) = scripts.watchdog.watch(|| call.call::<()>(value));
            *scripts.host.running.borrow_mut() = None;
            if let Err(error) = result {
                scripts.report("ui", &error);
            }
        });
    }

    fn listening(&self, entity: Entity, event: Event) -> Vec<Key> {
        self.running
            .range((entity, Rc::from(""))..)
            .take_while(|((other, _), _)| *other == entity)
            .map(|(key, _)| key.clone())
            .filter(|(_, file)| self.callback(file, event).is_some())
            .collect()
    }

    fn move_character(
        &mut self,
        file: &Rc<str>,
        character: Entity,
        body: &mut Body,
    ) -> mlua::Result<bool> {
        let Some(callback) = self.callback(file, Event::Move).cloned() else {
            return Ok(false);
        };
        let Some(Some(class)) = self.classes.get(file) else {
            return Ok(false);
        };
        let this = self.lua.create_table()?;
        this.raw_set("entity", self.host.handle(&self.lua, character)?)?;
        this.raw_set("position", vector(body.feet))?;
        this.raw_set("velocity", vector(body.motion.velocity))?;
        this.raw_set("grounded", body.motion.grounded)?;
        this.raw_set("rotation", Rotation(body.rotation))?;
        let state = self.lua.create_table()?;
        for (name, datum) in &body.state {
            let value = datum_to_script(&self.lua, &self.host, datum)?;
            state.raw_set(name.as_str(), value)?;
        }
        this.raw_set("state", state)?;
        this.set_metatable(Some(class.inherit.clone()))?;
        let dt = self.host.dt.get();
        let arguments = (this.clone(), InputRef::Current, dt);
        let (result, late) = self.watchdog.watch(|| callback.call::<()>(arguments));
        if let Err(error) = result {
            if late || is_out_of_memory(&error) {
                log::error!("{file} was stopped until it changes");
                self.broken.insert(file.clone());
            }
            return Err(error);
        }
        let velocity = from_vector(this.raw_get("velocity")?);
        if !velocity.is_finite() {
            return Err(Error::runtime("self.velocity is not usable"));
        }
        let rotation: mlua::UserDataRef<Rotation> = this.raw_get("rotation")?;
        let state = state_from_script(&this.raw_get("state")?)?;
        if state.len() > LARGEST_STATE {
            return Err(Error::runtime(format!(
                "self.state can hold up to {LARGEST_STATE} values"
            )));
        }
        body.motion.velocity = velocity.clamp_length_max(FASTEST);
        body.motion.grounded = this.raw_get("grounded")?;
        body.rotation = api::valid(&rotation)?;
        body.state = state;
        Ok(true)
    }

    pub fn touched(&mut self, world: &mut World, entity: Entity, other: Entity, began: bool) {
        let event = if began { Event::Touched } else { Event::Left };
        self.with(world, |scripts| scripts.tell(entity, event, other));
    }

    pub fn used(&mut self, world: &mut World, entity: Entity, player: Entity) {
        self.with(world, |scripts| scripts.tell(entity, Event::Used, player));
    }

    fn with(&mut self, world: &mut World, run: impl FnOnce(&mut Self)) {
        std::mem::swap(world, &mut self.host.world.borrow_mut());
        run(self);
        std::mem::swap(world, &mut self.host.world.borrow_mut());
    }

    fn tell(&mut self, entity: Entity, event: Event, other: Entity) {
        let mut next = entity;
        for _ in 0..DEEPEST_FAMILY {
            let keys = self.listening(next, event);
            if !keys.is_empty() {
                let other = match self.host.handle(&self.lua, other) {
                    Ok(other) => other,
                    Err(error) => return self.report(event.name(), &error),
                };
                for key in keys {
                    self.call(&key, event, other.clone());
                }
                return;
            }
            let parent = self.host.world.borrow().get::<Parent>(next).map(|p| p.0);
            match parent {
                Some(parent) => next = parent,
                None => return,
            }
        }
    }

    fn callback(&self, file: &Rc<str>, event: Event) -> Option<&Function> {
        self.classes.get(file)?.as_ref()?.callbacks[event as usize].as_ref()
    }

    fn call(&mut self, key: &Key, event: Event, arguments: impl IntoLuaMulti) {
        let Some(running) = self.running.get(key) else {
            return;
        };
        if running.stopped || !(event == Event::Removed || self.host.check(key.0).is_ok()) {
            return;
        }
        let Some(callback) = self.callback(&key.1, event) else {
            return;
        };
        let this = running.this.clone();
        *self.host.running.borrow_mut() = Some(key.clone());
        let (result, late) = self
            .watchdog
            .watch(|| callback.call::<()>((this, arguments)));
        *self.host.running.borrow_mut() = None;
        let Err(error) = result else { return };
        self.report(event.name(), &error);
        if late || is_out_of_memory(&error) {
            log::error!("{} was stopped until it changes", key.1);
            if let Some(running) = self.running.get_mut(key) {
                running.stopped = true;
            }
            let _ = self.lua.gc_collect();
        }
    }

    fn report(&mut self, doing: &str, error: &Error) {
        let text = describe(error);
        if self.reported.insert(text.clone()) {
            log::error!("script error in {doing}: {text}");
        }
        self.problem = Some(text);
    }

    fn sync(&mut self) {
        self.remove_orphans();
        let side = self.host.side;
        let mut found: BTreeSet<Key> = BTreeSet::new();
        let mut unknown: BTreeSet<Rc<str>> = BTreeSet::new();
        {
            let (classes, running) = (&self.classes, &self.running);
            let world = self.host.world.borrow();
            world.each::<(&Scripts,)>(|entity, (scripts,)| {
                for file in &scripts.0 {
                    if side == Side::Movement || Side::of(file) != side {
                        continue;
                    }
                    let file = match classes.get_key_value(file.as_str()) {
                        Some((file, _)) => file.clone(),
                        None => Rc::from(file.as_str()),
                    };
                    if !classes.contains_key(&file) {
                        unknown.insert(file.clone());
                    }
                    found.insert((entity, file));
                }
            });
            if found.len() == running.len() && running.keys().all(|key| found.contains(key)) {
                return;
            }
        }
        for file in unknown {
            let class = self.load(&file);
            self.classes.insert(file, class);
        }
        let old: Vec<Key> = self
            .running
            .keys()
            .filter(|key| !found.contains(key))
            .cloned()
            .collect();
        for key in old {
            if self.running.get(&key).is_some_and(|script| script.started) {
                self.call(&key, Event::Removed, ());
            }
            self.running.remove(&key);
            let stays = |owner: &Option<Key>| owner.as_ref() != Some(&key);
            let host = &self.host;
            host.panels
                .borrow_mut()
                .retain(|_, panel| stays(&panel.owner));
            host.screen
                .borrow_mut()
                .retain(|_, (owner, _)| stays(owner));
        }
        for key in found {
            if !self.running.contains_key(&key) {
                match self.start(&key) {
                    Ok(this) => {
                        let running = Running {
                            this,
                            started: false,
                            stopped: false,
                        };
                        self.running.insert(key, running);
                    }
                    Err(error) => self.report("start", &error),
                }
            }
        }
    }

    fn start(&self, key: &Key) -> mlua::Result<Table> {
        let this = self.lua.create_table()?;
        this.raw_set("entity", self.host.handle(&self.lua, key.0)?)?;
        if let Some(Some(class)) = self.classes.get(&key.1) {
            this.set_metatable(Some(class.inherit.clone()))?;
        }
        Ok(this)
    }

    fn remove_orphans(&mut self) {
        let mut created = self.host.created.borrow_mut();
        if created.is_empty() {
            return;
        }
        let mut world = self.host.world.borrow_mut();
        let orphans: Vec<Entity> = created
            .iter()
            .copied()
            .filter(|&entity| {
                let parent = world.get::<Parent>(entity).map(|parent| parent.0);
                parent.is_some_and(|parent| parent != Entity::NONE && !world.contains(parent))
            })
            .collect();
        for orphan in orphans {
            despawn_tree(&mut world, orphan);
        }
        created.retain(|&entity| world.contains(entity));
    }

    fn load(&mut self, file: &str) -> Option<Class> {
        let (result, _) = self
            .watchdog
            .watch(|| match self.host.run_file(&self.lua, file)? {
                Value::Table(module) => {
                    let inherit = self.lua.create_table()?;
                    inherit.raw_set("__index", &module)?;
                    if let Some(movement) = &self.movement
                        && module.metatable().is_none()
                    {
                        let more = self.lua.create_table()?;
                        more.raw_set("__index", movement)?;
                        module.set_metatable(Some(more))?;
                    }
                    let mut callbacks = [const { None }; Event::ALL.len()];
                    for event in Event::ALL {
                        callbacks[event as usize] = module.raw_get(event.name())?;
                    }
                    Ok(Class { inherit, callbacks })
                }
                other => Err(Error::runtime(format!(
                    "{file} has to return a table, but it returned {}",
                    other.type_name()
                ))),
            });
        result
            .inspect_err(|error| self.report("loading", error))
            .ok()
    }

    fn reload(&mut self) {
        self.host.files.borrow_mut().clear();
        self.host.modules.borrow_mut().clear();
        self.reported.clear();
        self.broken.clear();
        self.problem = None;
        let files: Vec<Rc<str>> = self.classes.keys().cloned().collect();
        for file in files {
            let Some(class) = self.load(&file) else {
                continue;
            };
            for ((_, _), running) in self.running.iter_mut().filter(|((_, f), _)| *f == file) {
                running.stopped = false;
                if let Err(error) = running.this.set_metatable(Some(class.inherit.clone())) {
                    log::error!("{file} could not be reloaded: {error}");
                }
            }
            self.classes.insert(file, Some(class));
        }
        log::info!("scripts reloaded");
    }
}

impl Movement for ScriptRunner {
    fn steer(
        &mut self,
        world: &mut World,
        character: Entity,
        body: &mut Body,
        intent: &PlayerIntent,
        dt: f32,
    ) -> bool {
        let file = world.get::<Scripts>(character).and_then(|scripts| {
            let file = scripts
                .0
                .iter()
                .find(|file| Side::of(file) == Side::Movement)?;
            let known = self.classes.get_key_value(file.as_str());
            Some(known.map_or_else(|| Rc::from(file.as_str()), |(known, _)| known.clone()))
        });
        let Some(file) = file.filter(|file| !self.broken.contains(file)) else {
            return false;
        };
        self.host.dt.set(dt);
        self.host.mover.set(character);
        *self.host.input.borrow_mut() = intent.clone();
        let mut steered = false;
        self.with(world, |scripts| {
            if !scripts.classes.contains_key(&file) {
                let class = scripts.load(&file);
                scripts.classes.insert(file.clone(), class);
            }
            match scripts.move_character(&file, character, body) {
                Ok(moved) => steered = moved,
                Err(error) => scripts.report("move", &error),
            }
        });
        steered
    }
}

pub struct SharedMovement(pub Rc<RefCell<ScriptRunner>>);

impl Movement for SharedMovement {
    fn steer(
        &mut self,
        world: &mut World,
        character: Entity,
        body: &mut Body,
        intent: &PlayerIntent,
        dt: f32,
    ) -> bool {
        self.0
            .borrow_mut()
            .steer(world, character, body, intent, dt)
    }
}

fn is_out_of_memory(error: &Error) -> bool {
    match error {
        Error::MemoryError(_) => true,
        Error::CallbackError { cause, .. } => is_out_of_memory(cause),
        _ => false,
    }
}

fn describe(error: &Error) -> String {
    let (text, trace) = match error {
        Error::CallbackError { traceback, cause } => (describe(cause), traceback.clone()),
        other => {
            let text = other.to_string();
            let text = text.strip_prefix("runtime error: ").unwrap_or(&text);
            match text.split_once("\nstack traceback:") {
                Some((text, trace)) => (text.to_owned(), trace.to_owned()),
                None => (text.to_owned(), String::new()),
            }
        }
    };
    if text.contains(".luau:") {
        return text;
    }
    let place = trace.lines().find_map(|line| {
        let line = line.trim();
        line.contains(".luau:")
            .then(|| line.split(": in ").next().unwrap_or(line).to_owned())
    });
    match place {
        Some(place) => format!("{}: {text}", place.trim_end_matches(':')),
        None => text,
    }
}
