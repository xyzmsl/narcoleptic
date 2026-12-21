mod api;
mod convert;
mod input;

use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

use mlua::{Error, Function, Lua, Result, Table, UserDataRef, Value};
use narcoleptic_ecs::Entity;

use self::{
    api::{Handle, Rotation},
    convert::{from_vector, to_script, to_var, vector},
    input::InputRef,
};
use crate::{
    host::{Host, Side},
    problem::{self, Problem, problem},
    runtime::{Event, Events, Runtime},
    var::{Call, Var},
    watchdog::Watchdog,
};

const MEMORY: usize = 64 << 20;

pub struct State {
    host: Rc<Host>,
    handles: RefCell<Option<Table>>,
    modules: RefCell<BTreeMap<String, Option<Value>>>,
}

impl State {
    fn of(lua: &Lua) -> Result<Rc<Self>> {
        lua.app_data_ref::<Rc<Self>>()
            .map(|state| state.clone())
            .ok_or_else(|| Error::runtime("this is not available here"))
    }

    fn handle(&self, lua: &Lua, entity: Entity) -> Result<Value> {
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

    fn run_file(&self, lua: &Lua, file: &str) -> Result<Value> {
        let text = self.host.read_file(file)?;
        let environment = lua.create_table()?;
        let inherit = lua.create_table()?;
        inherit.raw_set("__index", lua.globals())?;
        environment.set_metatable(Some(inherit))?;
        lua.load(text)
            .set_name(format!("={file}"))
            .set_environment(environment)
            .eval()
    }

    fn require(&self, lua: &Lua, name: &str) -> Result<Value> {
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
}

struct Class {
    inherit: Table,
    callbacks: [Option<Function>; Event::ALL.len()],
}

pub struct Luau {
    classes: BTreeMap<String, Class>,
    instances: BTreeMap<u32, Table>,
    movement: Option<Table>,
    state: Rc<State>,
    watchdog: Watchdog,
    lua: Lua,
}

impl Drop for Luau {
    fn drop(&mut self) {
        self.state.handles.borrow_mut().take();
        self.state.modules.borrow_mut().clear();
    }
}

impl Luau {
    pub fn new(host: Rc<Host>) -> Result<Self> {
        let lua = Lua::new();
        let movement = host.side == Side::Movement;
        let handles = lua.create_table()?;
        let weak = lua.create_table()?;
        weak.raw_set("__mode", "v")?;
        handles.set_metatable(Some(weak))?;
        let state = Rc::new(State {
            host,
            handles: RefCell::new(Some(handles)),
            modules: RefCell::default(),
        });
        api::install(&lua, &state)?;
        let movement = movement.then(|| api::movement(&lua)).transpose()?;
        lua.set_memory_limit(MEMORY)?;
        Ok(Self {
            classes: BTreeMap::new(),
            instances: BTreeMap::new(),
            movement,
            state,
            watchdog: Watchdog::luau(&lua),
            lua,
        })
    }

    fn class(&self, file: &str) -> Result<&Class> {
        self.classes
            .get(file)
            .ok_or_else(|| Error::runtime(format!("{file} is not loaded")))
    }

    fn watch<T>(&self, run: impl FnOnce() -> Result<T>) -> problem::Result<T> {
        let (result, late) = self.watchdog.watch(run);
        result.map_err(|error| {
            let fatal = late || is_out_of_memory(&error);
            if fatal {
                let _ = self.lua.gc_collect();
            }
            Problem {
                text: describe(&error),
                fatal,
            }
        })
    }

    fn load_class(&self, file: &str) -> Result<Class> {
        let module = match self.state.run_file(&self.lua, file)? {
            Value::Table(module) => module,
            other => {
                return Err(Error::runtime(format!(
                    "{file} has to return a table, but it returned {}",
                    other.type_name()
                )));
            }
        };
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

    fn move_character(&self, file: &str, character: Entity) -> Result<()> {
        let class = self.class(file)?;
        let Some(callback) = &class.callbacks[Event::Move as usize] else {
            return Ok(());
        };
        let (lua, host) = (&self.lua, &self.state.host);
        let this = lua.create_table()?;
        this.raw_set("entity", self.state.handle(lua, character)?)?;
        {
            let body = host.body.borrow();
            this.raw_set("position", vector(body.feet))?;
            this.raw_set("velocity", vector(body.motion.velocity))?;
            this.raw_set("grounded", body.motion.grounded)?;
            this.raw_set("rotation", Rotation(body.rotation))?;
            let state = lua.create_table()?;
            for (name, datum) in &body.state {
                let value = to_script(lua, &self.state, &datum.into(), false)?;
                state.raw_set(name.as_str(), value)?;
            }
            this.raw_set("state", state)?;
        }
        this.set_metatable(Some(class.inherit.clone()))?;
        callback.call::<()>((this.clone(), InputRef(None), host.dt.get()))?;

        let velocity = from_vector(this.raw_get("velocity")?);
        let grounded = this.raw_get("grounded")?;
        let rotation = this.raw_get::<UserDataRef<Rotation>>("rotation")?.0;
        let state = match to_var(&self.state, &this.raw_get("state")?)? {
            Var::Table(state) => state
                .iter()
                .map(|(name, value)| Ok((name.clone(), value.to_datum(name)?)))
                .collect::<Result<_>>()?,
            _ => {
                return Err(Error::runtime("self.state has to use only text as keys"));
            }
        };
        let mut body = host.body.borrow_mut();
        body.motion.velocity = velocity;
        body.motion.grounded = grounded;
        body.rotation = rotation;
        body.state = state;
        Ok(())
    }
}

impl Runtime for Luau {
    fn load(&mut self, file: &str) -> problem::Result<Events> {
        let class = self.watch(|| self.load_class(file))?;
        let mut events = Events::default();
        for event in Event::ALL {
            if class.callbacks[event as usize].is_some() {
                events.add(event);
            }
        }
        self.classes.insert(file.to_owned(), class);
        Ok(events)
    }

    fn create(&mut self, id: u32, file: &str, entity: Entity) -> problem::Result<()> {
        let this = self.watch(|| {
            let this = self.lua.create_table()?;
            this.raw_set("entity", self.state.handle(&self.lua, entity)?)?;
            if let Some(class) = self.classes.get(file) {
                this.set_metatable(Some(class.inherit.clone()))?;
            }
            Ok(this)
        })?;
        self.instances.insert(id, this);
        Ok(())
    }

    fn renew(&mut self, id: u32, file: &str) -> problem::Result<bool> {
        self.watch(|| {
            if let Some(this) = self.instances.get(&id) {
                this.set_metatable(Some(self.class(file)?.inherit.clone()))?;
            }
            Ok(true)
        })
    }

    fn call(
        &mut self,
        id: u32,
        file: &str,
        event: Event,
        arguments: Vec<Var>,
    ) -> problem::Result<()> {
        self.watch(|| {
            let callback = &self.class(file)?.callbacks[event as usize];
            let (Some(callback), Some(this)) = (callback, self.instances.get(&id)) else {
                return Ok(());
            };
            let arguments = arguments
                .iter()
                .map(|argument| to_script(&self.lua, &self.state, argument, false))
                .collect::<Result<mlua::MultiValue>>()?;
            callback.call((this, arguments))
        })
    }

    fn steer(&mut self, file: &str, character: Entity) -> problem::Result<()> {
        self.watch(|| self.move_character(file, character))
    }

    fn answer(&mut self, call: &Call, value: Option<f32>) -> problem::Result<()> {
        match call {
            Call::Luau(call) => self.watch(|| call.call(value)),
            Call::Other(_) => Err(problem("this function is gone")),
        }
    }

    fn forget(&mut self, id: u32) {
        self.instances.remove(&id);
    }

    fn reload(&mut self) {
        self.state.modules.borrow_mut().clear();
    }

    fn memory(&self) -> usize {
        self.lua.used_memory()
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
