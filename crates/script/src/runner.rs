use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    rc::Rc,
};

use mlua::{Error, Function, IntoLuaMulti, Lua, Table, Value};
use narcoleptic_assets::Assets;
use narcoleptic_ecs::{Entity, Registry, World};
use narcoleptic_scene::{Parent, Scripts, despawn_tree};

use crate::{
    api,
    host::{Host, Side, Sound},
    watchdog::Watchdog,
};

const MEMORY: usize = 64 << 20;
const TICKS_BETWEEN_LOOKS: u32 = 30;
const DEEPEST_FAMILY: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    Start,
    Tick,
    Touched,
    Left,
    Used,
    Removed,
}

impl Event {
    const ALL: [Self; 6] = [
        Self::Start,
        Self::Tick,
        Self::Touched,
        Self::Left,
        Self::Used,
        Self::Removed,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Tick => "tick",
            Self::Touched => "touched",
            Self::Left => "left",
            Self::Used => "used",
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

type Key = (Entity, Rc<str>);

pub struct ScriptRunner {
    running: BTreeMap<Key, Running>,
    classes: BTreeMap<Rc<str>, Option<Class>>,
    host: Rc<Host>,
    watchdog: Watchdog,
    reported: HashSet<String>,
    problem: Option<String>,
    ticks: u32,
    lua: Lua,
}

impl Drop for ScriptRunner {
    fn drop(&mut self) {
        self.host.handles.borrow_mut().take();
        self.host.modules.borrow_mut().clear();
    }
}

impl ScriptRunner {
    pub fn new(side: Side, registry: Registry, assets: Rc<Assets>) -> Self {
        let lua = Lua::new();
        let host = Rc::new(Host::new(side, registry, assets));
        api::install(&lua, &host)
            .and_then(|()| lua.set_memory_limit(MEMORY))
            .expect("a new script environment can always be set up");
        Self {
            running: BTreeMap::new(),
            classes: BTreeMap::new(),
            watchdog: Watchdog::new(&lua),
            host,
            reported: HashSet::new(),
            problem: None,
            ticks: 0,
            lua,
        }
    }

    pub fn set_players(&mut self, players: impl IntoIterator<Item = Entity>) {
        let mut known = self.host.players.borrow_mut();
        known.clear();
        known.extend(players);
    }

    pub fn take_sounds(&mut self) -> Vec<Sound> {
        self.host.sounds.take()
    }

    pub fn screen(&self) -> Vec<String> {
        self.host.screen.borrow().values().cloned().collect()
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

    pub fn tick(&mut self, world: &mut World, dt: f32) {
        self.with(world, |scripts| {
            scripts.ticks += 1;
            if scripts.ticks.is_multiple_of(TICKS_BETWEEN_LOOKS) && scripts.host.files_changed() {
                scripts.reload();
            }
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
            let first = (next, Rc::from(""));
            let keys: Vec<Key> = self
                .running
                .range(first..)
                .take_while(|((entity, _), _)| *entity == next)
                .map(|(key, _)| key.clone())
                .filter(|(_, file)| self.callback(file, event).is_some())
                .collect();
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
        let (result, late) = self
            .watchdog
            .watch(|| callback.call::<()>((this, arguments)));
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
        let client = self.host.side == Side::Client;
        let mut found: BTreeSet<Key> = BTreeSet::new();
        let mut unknown: BTreeSet<Rc<str>> = BTreeSet::new();
        {
            let (classes, running) = (&self.classes, &self.running);
            let world = self.host.world.borrow();
            world.each::<(&Scripts,)>(|entity, (scripts,)| {
                for file in &scripts.0 {
                    if file.ends_with(".client.luau") != client {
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
