use std::{
    cell::{Ref, RefCell},
    collections::{BTreeMap, BTreeSet, HashSet, btree_map::Entry},
    path::PathBuf,
    rc::Rc,
};

use narcoleptic_assets::Assets;
use narcoleptic_ecs::{Entity, Registry, World};
use narcoleptic_physics::{Body, History, Movement, Physics, PlayerIntent};
use narcoleptic_scene::{Parent, Scripts, despawn_tree};

use crate::{
    host::{Host, Key, Message, Side, Sound, View},
    language::{Language, is_script},
    luau::Luau,
    problem::{Problem, Result, problem},
    runtime::{Event, Events, Runtime},
    ui::{Kind, Panel, UiChange, UiEvent},
    var::Var,
};

const MOST_IDLE_FUNCTIONS: usize = 1000;
const TICKS_BETWEEN_LOOKS: u32 = 30;
const DEEPEST_FAMILY: usize = 64;

struct Running {
    id: u32,
    started: bool,
    stopped: bool,
}

pub struct ScriptRunner {
    running: BTreeMap<Key, Running>,
    classes: BTreeMap<Rc<str>, Option<Events>>,
    runtimes: BTreeMap<Language, Option<Box<dyn Runtime>>>,
    host: Rc<Host>,
    reported: HashSet<String>,
    problem: Option<String>,
    ticks: u32,
    broken: BTreeSet<Rc<str>>,
    next: u32,
}

impl Drop for ScriptRunner {
    fn drop(&mut self) {
        self.host.panels.borrow_mut().clear();
        self.host.memory.borrow_mut().clear();
    }
}

impl ScriptRunner {
    pub fn new(side: Side, registry: Registry, assets: Rc<Assets>) -> Self {
        let host = Rc::new(Host::new(side, registry, assets));
        if side == Side::Client {
            let physics = Rc::new(RefCell::new(Physics::follower()));
            *host.physics.borrow_mut() = Some(physics);
        }
        Self {
            running: BTreeMap::new(),
            classes: BTreeMap::new(),
            runtimes: BTreeMap::new(),
            host,
            reported: HashSet::new(),
            problem: None,
            ticks: 0,
            broken: BTreeSet::new(),
            next: 0,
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
        self.runtimes
            .values()
            .flatten()
            .map(|runtime| runtime.memory())
            .sum()
    }

    pub fn len(&self) -> usize {
        self.running.len()
    }

    pub fn is_empty(&self) -> bool {
        self.running.is_empty()
    }

    pub fn refresh(&mut self) {
        self.ticks += 1;
        if self.ticks.is_multiple_of(TICKS_BETWEEN_LOOKS) {
            let changed = self.host.changed();
            if !changed.is_empty() {
                self.reload(&changed);
            }
        }
    }

    pub fn tick(&mut self, world: &mut World, dt: f32) {
        self.with(world, |scripts| {
            scripts.host.dt.set(dt);
            scripts.host.stale.set(true);
            scripts.refresh();
            scripts.sync();
            scripts.forget_functions();
            let keys: Vec<Key> = scripts.running.keys().cloned().collect();
            for key in keys {
                if let Some(Some(_)) = scripts.classes.get(&key.1)
                    && let Some(running) = scripts.running.get_mut(&key)
                    && !running.started
                {
                    running.started = true;
                    scripts.call(&key, Event::Start, Vec::new());
                }
                scripts.call(&key, Event::Tick, vec![dt.into()]);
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
                .filter(|((_, file), _)| scripts.hears(file, Event::Frame))
                .map(|(key, _)| key.clone())
                .collect();
            for key in keys {
                scripts.call(&key, Event::Frame, vec![dt.into()]);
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
            let data = scripts.host.var_of(&message.data);
            let player = Var::from(message.player.unwrap_or(Entity::NONE));
            for key in keys {
                let arguments = vec![message.name.clone().into(), data.clone(), player.clone()];
                scripts.call(&key, Event::Message, arguments);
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
            let started = scripts
                .running
                .iter()
                .filter(|(_, running)| running.started);
            let keys: Vec<Key> = started.map(|(key, _)| key.clone()).collect();
            for key in keys {
                scripts.call(&key, event, vec![player.into()]);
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
            (call, panel.owner.clone(), panel.language)
        };
        let value = match event.change {
            UiChange::Moved(value) => Some(value),
            _ => None,
        };
        self.with(world, |scripts| {
            let (call, owner, language) = call;
            let running = owner.as_ref().and_then(|owner| scripts.running.get(owner));
            if running.is_some_and(|running| running.stopped) {
                return;
            }
            *scripts.host.running.borrow_mut() = owner.clone();
            let result = scripts
                .runtime(language)
                .and_then(|r| r.answer(&call, value));
            *scripts.host.running.borrow_mut() = None;
            if let Err(error) = result {
                scripts.report("ui", &error);
                if let Some(owner) = owner.filter(|_| error.fatal) {
                    scripts.stop(&owner);
                }
            }
        });
    }

    fn listening(&self, entity: Entity, event: Event) -> Vec<Key> {
        self.running
            .range((entity, Rc::from(""))..)
            .take_while(|((other, _), _)| *other == entity)
            .map(|(key, _)| key.clone())
            .filter(|(_, file)| self.hears(file, event))
            .collect()
    }

    fn move_character(&mut self, file: &Rc<str>, character: Entity, body: &mut Body) -> bool {
        if !self.hears(file, Event::Move) {
            return false;
        }
        self.host.body.borrow_mut().clone_from(body);
        *self.host.running.borrow_mut() = Some((character, file.clone()));
        let result = self
            .runtime_of(file)
            .and_then(|runtime| runtime.steer(file, character))
            .and_then(|()| self.host.finish_steering());
        *self.host.running.borrow_mut() = None;
        match result {
            Ok(()) => {
                std::mem::swap(body, &mut self.host.body.borrow_mut());
                true
            }
            Err(error) => {
                self.report("move", &error);
                if error.fatal {
                    log::error!("{file} was stopped until it changes");
                    self.broken.insert(file.clone());
                }
                false
            }
        }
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
                for key in keys {
                    self.call(&key, event, vec![other.into()]);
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

    fn hears(&self, file: &Rc<str>, event: Event) -> bool {
        matches!(self.classes.get(file), Some(Some(events)) if events.has(event))
    }

    fn runtime_of(&mut self, file: &str) -> Result<&mut Box<dyn Runtime>> {
        let language = Language::of(file).filter(|_| is_script(file));
        let language = language.ok_or_else(|| {
            let endings = Language::ALL.map(|language| format!(".{}", language.ending()));
            problem(format!(
                "{file} is not a script. The name has to end in {}",
                endings.join(", ")
            ))
        })?;
        self.runtime(language)
    }

    fn runtime(&mut self, language: Language) -> Result<&mut Box<dyn Runtime>> {
        self.host.language.set(language);
        let runtime = match self.runtimes.entry(language.engine()) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(empty) => {
                let new = start(language, &self.host)
                    .inspect_err(|error| log::error!("{}: {error}", language.name()));
                empty.insert(new.ok())
            }
        };
        runtime
            .as_mut()
            .ok_or_else(|| problem(format!("{} is not available here", language.name())))
    }

    fn call(&mut self, key: &Key, event: Event, arguments: Vec<Var>) {
        let Some(running) = self.running.get(key) else {
            return;
        };
        if running.stopped
            || !self.hears(&key.1, event)
            || !(event == Event::Removed || self.host.check(key.0).is_ok())
        {
            return;
        }
        let id = running.id;
        *self.host.running.borrow_mut() = Some(key.clone());
        let result = self
            .runtime_of(&key.1)
            .and_then(|runtime| runtime.call(id, &key.1, event, arguments));
        *self.host.running.borrow_mut() = None;
        let Err(error) = result else { return };
        self.report(event.name(), &error);
        if error.fatal {
            self.stop(key);
        }
    }

    fn stop(&mut self, key: &Key) {
        log::error!("{} was stopped until it changes", key.1);
        if let Some(running) = self.running.get_mut(key) {
            running.stopped = true;
        }
    }

    fn report(&mut self, doing: &str, error: &Problem) {
        if self.reported.insert(error.text.clone()) {
            log::error!("script error in {doing}: {error}");
        }
        self.problem = Some(error.text.clone());
    }

    fn forget_functions(&mut self) {
        for (language, runtime) in &mut self.runtimes {
            let Some(runtime) = runtime else { continue };
            if runtime.functions() < MOST_IDLE_FUNCTIONS {
                continue;
            }
            let mut used = BTreeSet::new();
            for panel in self.host.panels.borrow().values() {
                if panel.language.engine() == *language {
                    panel.functions(&mut used);
                }
            }
            runtime.keep_functions(&used);
        }
    }

    fn clear_shown(&self, key: &Key) {
        let stays = |owner: &Option<Key>| owner.as_ref() != Some(key);
        let host = &self.host;
        host.panels
            .borrow_mut()
            .retain(|_, panel| stays(&panel.owner));
        host.screen
            .borrow_mut()
            .retain(|_, (owner, _)| stays(owner));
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
                self.call(&key, Event::Removed, Vec::new());
            }
            self.clear_shown(&key);
            if let Some(running) = self.running.remove(&key)
                && let Ok(runtime) = self.runtime_of(&key.1)
            {
                runtime.forget(running.id);
            }
        }
        for key in found {
            if self.running.contains_key(&key) {
                continue;
            }
            let id = self.create(&key);
            let running = Running {
                id,
                started: false,
                stopped: false,
            };
            self.running.insert(key, running);
        }
    }

    fn create(&mut self, key: &Key) -> u32 {
        self.next += 1;
        let id = self.next;
        if let Some(Some(_)) = self.classes.get(&key.1) {
            *self.host.running.borrow_mut() = Some(key.clone());
            let created = self
                .runtime_of(&key.1)
                .and_then(|runtime| runtime.create(id, &key.1, key.0));
            *self.host.running.borrow_mut() = None;
            if let Err(error) = created {
                self.report("start", &error);
            }
        }
        id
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

    fn load(&mut self, file: &str) -> Option<Events> {
        let loaded = self.runtime_of(file).and_then(|runtime| runtime.load(file));
        loaded
            .inspect_err(|error| self.report("loading", error))
            .ok()
    }

    fn reload(&mut self, changed: &BTreeSet<Language>) {
        self.host.forget_files(changed);
        self.reported.clear();
        self.broken.clear();
        self.problem = None;
        for language in changed {
            if let Ok(runtime) = self.runtime(*language) {
                runtime.reload();
            }
        }
        let files: Vec<Rc<str>> = self
            .classes
            .keys()
            .filter(|file| {
                let language = Language::of(file).map(Language::engine);
                language.is_some_and(|language| changed.contains(&language))
            })
            .cloned()
            .collect();
        for file in files {
            let keys = self.running.keys().filter(|(_, other)| *other == file);
            let keys: Vec<Key> = keys.cloned().collect();
            let loaded = self.load(&file);
            if loaded.is_none() && !Language::of(&file).is_some_and(Language::is_compiled) {
                continue;
            }
            let known = self.classes.insert(file.clone(), loaded).flatten();
            for key in keys {
                self.renew(&key, known.is_some());
            }
        }
        log::info!("scripts reloaded");
    }

    fn renew(&mut self, key: &Key, known: bool) {
        let Some(running) = self.running.get_mut(key) else {
            return;
        };
        running.stopped = false;
        let id = running.id;
        let renewed = self
            .runtime_of(&key.1)
            .and_then(|runtime| Ok(known && runtime.renew(id, &key.1)?));
        match renewed {
            Ok(true) => {}
            Ok(false) => {
                self.clear_shown(key);
                let id = self.create(key);
                if let Some(running) = self.running.get_mut(key) {
                    running.id = id;
                    running.started = false;
                }
            }
            Err(error) => self.report("loading", &error),
        }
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
            steered = scripts.move_character(&file, character, body);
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

fn start(language: Language, host: &Rc<Host>) -> Result<Box<dyn Runtime>> {
    match language {
        Language::Luau => Luau::new(host.clone())
            .map(|luau| Box::new(luau) as _)
            .map_err(|error| problem(error.to_string())),
        #[cfg(feature = "javascript")]
        Language::JavaScript | Language::TypeScript => {
            Ok(Box::new(crate::javascript::JavaScript::new(host.clone())?))
        }
        #[cfg(feature = "python")]
        Language::Python => Ok(Box::new(crate::python::Python::new(host.clone())?)),
        #[cfg(feature = "compiled")]
        Language::Rust | Language::Cpp => Ok(Box::new(crate::compiled::Compiled::new(
            language,
            host.clone(),
        ))),
        #[allow(unreachable_patterns)]
        _ => Err(problem("this language is not part of this build")),
    }
}
