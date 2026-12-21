#[cfg(feature = "typescript")]
mod types;

use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    path::{Component, Path},
    rc::Rc,
};

use narcoleptic_ecs::Entity;
use rquickjs::{
    Array, CatchResultExt, CaughtError, Context, Ctx, Error, Exception, Function, Module, Object,
    Persistent, Result as JsResult, Runtime as Engine, Value,
    function::{Args, Rest},
    loader::{ImportAttributes, Loader, Resolver},
    module::Declared,
};

use crate::{
    core::Op,
    host::{Host, Side},
    problem::{Problem, Result, problem},
    runtime::{Event, Events, Runtime},
    var::{Call, DEEPEST, MOST_ITEMS, Var},
    watchdog::{TOO_LONG, Watchdog},
};

const PRELUDE: &str = include_str!("prelude.js");
const PRELUDE_NAME: &str = "narcoleptic";
const MEMORY: usize = 64 << 20;
const STACK: usize = 512 << 10;

type Hooks = RefCell<Option<Persistent<Object<'static>>>>;

struct State {
    host: Rc<Host>,
    version: Cell<u32>,
    hooks: Hooks,
}

impl State {
    fn hooks<'js>(&self, ctx: &Ctx<'js>) -> JsResult<Object<'js>> {
        let hooks = self.hooks.borrow().clone();
        match hooks {
            Some(hooks) => hooks.restore(ctx),
            None => Err(Exception::throw_message(ctx, "this is not available here")),
        }
    }

    fn versioned(&self, file: &str) -> String {
        format!("{file}?{}", self.version.get())
    }

    fn declare<'js>(&self, ctx: &Ctx<'js>, file: &str) -> JsResult<Module<'js, Declared>> {
        let throw = |problem: Problem| Exception::throw_message(ctx, &problem.text);
        let text = self.host.read_file(file).map_err(throw)?;
        #[cfg(feature = "typescript")]
        let text = if file.ends_with(".ts") {
            types::strip(file, text).map_err(throw)?
        } else {
            text
        };
        Module::declare(ctx.clone(), self.versioned(file), text)
    }

    fn call<'js>(
        &self,
        ctx: &Ctx<'js>,
        op: usize,
        arguments: Vec<Value<'js>>,
    ) -> JsResult<Value<'js>> {
        let hooks = self.hooks(ctx)?;
        let mut left = MOST_ITEMS;
        let arguments = arguments
            .into_iter()
            .map(|argument| from_js(&hooks, &self.host, argument, DEEPEST, &mut left))
            .collect::<JsResult<_>>()?;
        let result = match Op::ALL.get(op) {
            Some(op) => self.host.call(*op, arguments),
            None => Err(problem("there is no such function")),
        };
        let result = result.map_err(|error| Exception::throw_message(ctx, &error.text))?;
        let fixed = matches!(
            Op::ALL.get(op),
            Some(Op::Look | Op::Get | Op::GetField | Op::Recall)
        );
        to_js(ctx, &hooks, &result, fixed)
    }
}

fn from_js<'js>(
    hooks: &Object<'js>,
    host: &Host,
    value: Value<'js>,
    deeper: usize,
    left: &mut usize,
) -> JsResult<Var> {
    let ctx = value.ctx().clone();
    let fail = |text: &str| Exception::throw_message(&ctx, text);
    *left = left
        .checked_sub(1)
        .ok_or_else(|| fail("this is too much at once"))?;
    if value.is_null() || value.is_undefined() {
        return Ok(Var::Nil);
    }
    if let Some(value) = value.as_bool() {
        return Ok(Var::Bool(value));
    }
    if let Some(value) = value.as_number() {
        return Ok(Var::Number(value));
    }
    if let Some(text) = value.as_string() {
        return Ok(Var::Text(text.to_string()?));
    }
    if let Some(function) = value.as_function() {
        let id = hooks
            .get::<_, Function>("remember")?
            .call((function.clone(),))?;
        return Ok(Var::Function(Call::Other(id)));
    }
    let deeper = deeper
        .checked_sub(1)
        .ok_or_else(|| fail("these tables are nested too deeply"))?;
    if let Some(items) = value.as_array() {
        let items = items.iter::<Value>();
        let items = items.map(|item| from_js(hooks, host, item?, deeper, left));
        return Ok(Var::List(items.collect::<JsResult<_>>()?));
    }
    let Some(object) = value.as_object() else {
        return Err(fail("this can't be used as a value"));
    };
    let entity = |object: &Object<'js>| -> JsResult<Entity> {
        let (low, high): (f64, f64) = (object.get("$low")?, object.get("$high")?);
        Ok(Entity::from_bits((high as u64) << 32 | low as u64))
    };
    let kind = object.get::<_, Option<i32>>("$").ok().flatten();
    Ok(match kind {
        Some(1) => {
            let part = |name| object.get::<_, f64>(name).map(|part| part as f32);
            Var::Vector([part("x")?, part("y")?, part("z")?].into())
        }
        Some(2) => {
            let part = |name| object.get::<_, f64>(name).map(|part| part as f32);
            let parts = [part("x")?, part("y")?, part("z")?, part("w")?];
            Var::Rotation(glam::Quat::from_array(parts))
        }
        Some(3) => entity(object)?.into(),
        Some(4) => {
            let name: String = object.get("$name")?;
            let entity = entity(&object.get("$entity")?)?;
            let value = host
                .component(&name)
                .and_then(|info| host.get(entity, info))
                .map_err(|error| fail(&error.text))?;
            if value == Var::Nil {
                return Err(fail(&format!("this entity has no {name} any more")));
            }
            value
        }
        _ => {
            let mut table = std::collections::BTreeMap::new();
            for pair in object.props::<String, Value>() {
                let (name, item) = pair?;
                let item = from_js(hooks, host, item, deeper, left)?;
                if item != Var::Nil {
                    table.insert(name, item);
                }
            }
            Var::Table(table)
        }
    })
}

fn to_js<'js>(ctx: &Ctx<'js>, hooks: &Object<'js>, var: &Var, fixed: bool) -> JsResult<Value<'js>> {
    let make = |name| hooks.get::<_, Function>(name);
    let freeze = |object: &Object<'js>| -> JsResult<()> {
        if fixed {
            let known: Object = ctx.globals().get("Object")?;
            known
                .get::<_, Function>("freeze")?
                .call::<_, ()>((object.clone(),))?;
        }
        Ok(())
    };
    Ok(match var {
        Var::Nil | Var::Function(_) => Value::new_undefined(ctx.clone()),
        Var::Bool(value) => Value::new_bool(ctx.clone(), *value),
        Var::Number(value) => Value::new_number(ctx.clone(), *value),
        Var::Text(text) => rquickjs::String::from_str(ctx.clone(), text)?.into_value(),
        Var::Vector(value) => {
            make("vector")?.call((f64::from(value.x), f64::from(value.y), f64::from(value.z)))?
        }
        Var::Rotation(value) => {
            let [x, y, z, w] = value.to_array().map(f64::from);
            make("rotation")?.call((x, y, z, w))?
        }
        Var::Entity(entity) => {
            let bits = entity.to_bits();
            make("entity")?.call((bits as u32 as f64, (bits >> 32) as f64))?
        }
        Var::List(items) => {
            let list = Array::new(ctx.clone())?;
            for (i, item) in items.iter().enumerate() {
                list.set(i, to_js(ctx, hooks, item, fixed)?)?;
            }
            freeze(list.as_object())?;
            list.into_value()
        }
        Var::Table(items) => {
            let table = Object::new(ctx.clone())?;
            for (name, item) in items {
                table.set(name.as_str(), to_js(ctx, hooks, item, fixed)?)?;
            }
            freeze(&table)?;
            table.into_value()
        }
    })
}

struct Files(Rc<State>);

impl Resolver for Files {
    fn resolve<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        base: &str,
        name: &str,
        _: Option<ImportAttributes<'js>>,
    ) -> JsResult<String> {
        let base = base.split_once('?').map_or(base, |(file, _)| file);
        let folder = Path::new(base).parent().filter(|_| name.starts_with('.'));
        let mut parts: Vec<String> = Vec::new();
        for part in folder.unwrap_or(Path::new("")).join(name).components() {
            match part {
                Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
                Component::ParentDir => {
                    parts.pop();
                }
                _ => {}
            }
        }
        let file = parts.join("/");
        ["", ".ts", ".js"]
            .into_iter()
            .map(|ending| format!("{file}{ending}"))
            .find(|file| {
                let script = file.ends_with(".js") || file.ends_with(".ts");
                script
                    && self
                        .0
                        .host
                        .assets
                        .path(file)
                        .is_ok_and(|path| path.is_file())
            })
            .map(|file| self.0.versioned(&file))
            .ok_or_else(|| Exception::throw_message(ctx, &format!("there is no script {name}")))
    }
}

impl Loader for Files {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
        _: Option<ImportAttributes<'js>>,
    ) -> JsResult<Module<'js, Declared>> {
        let file = name.split_once('?').map_or(name, |(file, _)| file);
        self.0.declare(ctx, file)
    }
}

pub struct JavaScript {
    state: Rc<State>,
    watchdog: Watchdog,
    context: Context,
    engine: Engine,
}

impl Drop for JavaScript {
    fn drop(&mut self) {
        self.state.hooks.borrow_mut().take();
        self.engine.set_interrupt_handler(None);
    }
}

impl JavaScript {
    pub fn new(host: Rc<Host>) -> Result<Self> {
        let failed = |error: Error| problem(error.to_string());
        let engine = Engine::new().map_err(failed)?;
        engine.set_memory_limit(MEMORY);
        engine.set_max_stack_size(STACK);
        let side = match host.side {
            Side::Server => "server",
            Side::Client => "client",
            Side::Movement => "movement",
        };
        let state = Rc::new(State {
            host,
            version: Cell::new(1),
            hooks: RefCell::default(),
        });
        engine.set_loader(Files(state.clone()), Files(state.clone()));
        let watchdog = Watchdog::new(|| {});
        let watched = watchdog.watched();
        engine.set_interrupt_handler(Some(Box::new(move || watched.is_expired())));
        let context = Context::full(&engine).map_err(failed)?;
        let setup = context.with(|ctx| {
            let result = (|| {
                let mut options = rquickjs::context::EvalOptions::default();
                options.filename = Some(PRELUDE_NAME.to_owned());
                let prelude: Function = ctx.eval_with_options(PRELUDE, options)?;
                let caller = state.clone();
                let call =
                    any_context(move |ctx, op, arguments| caller.call(&ctx, op, arguments.0));
                let call = Function::new(ctx.clone(), call)?;
                let names: Vec<&str> = Op::ALL.iter().map(|op| op.name()).collect();
                let hooks: Object = prelude.call((call, names, side))?;
                *state.hooks.borrow_mut() = Some(Persistent::save(&ctx, hooks));
                Ok(())
            })();
            result.catch(&ctx).map_err(|error| explain(&error))
        });
        setup?;
        Ok(Self {
            state,
            watchdog,
            context,
            engine,
        })
    }

    fn run<T>(
        &self,
        run: impl for<'js> FnOnce(&Ctx<'js>, &Object<'js>) -> JsResult<T>,
    ) -> Result<T> {
        let (result, late) = self.watchdog.watch(|| {
            self.context.with(|ctx| {
                let result = (|| {
                    let hooks = self.state.hooks(&ctx)?;
                    let result = run(&ctx, &hooks)?;
                    let _ = ctx.drain_jobs();
                    Ok(result)
                })();
                result.catch(&ctx).map_err(|error| explain(&error))
            })
        });
        result.map_err(|mut error| {
            let text = &mut error.text;
            if late {
                *text = text.replace("interrupted", TOO_LONG);
            }
            error.fatal = late || text.contains("out of memory");
            if error.fatal {
                self.engine.run_gc();
            }
            error
        })
    }

    fn entity<'js>(
        &self,
        ctx: &Ctx<'js>,
        hooks: &Object<'js>,
        entity: Entity,
    ) -> JsResult<Value<'js>> {
        to_js(ctx, hooks, &entity.into(), false)
    }
}

fn any_context<F>(call: F) -> F
where
    F: for<'js> Fn(Ctx<'js>, usize, Rest<Value<'js>>) -> JsResult<Value<'js>> + 'static,
{
    call
}

fn explain(error: &CaughtError) -> Problem {
    let (text, stack) = match error {
        CaughtError::Exception(exception) => (
            exception.message().unwrap_or_default(),
            exception.stack().unwrap_or_default(),
        ),
        CaughtError::Value(value) => {
            let text = value.as_string().and_then(|text| text.to_string().ok());
            (text.unwrap_or_else(|| format!("{value:?}")), String::new())
        }
        CaughtError::Error(error) => (error.to_string(), String::new()),
    };
    let place = stack.lines().find_map(|line| {
        let (file, rest) = line.split_once('?')?;
        let file = file.rsplit(['(', ' ']).next()?;
        let line = rest.split(':').nth(1)?.trim_end_matches(')');
        Some(format!("{file}:{line}: "))
    });
    let place = place.filter(|place| !text.starts_with(place.as_str()));
    problem(format!("{}{text}", place.unwrap_or_default()))
}

impl Runtime for JavaScript {
    fn load(&mut self, file: &str) -> Result<Events> {
        #[cfg(not(feature = "typescript"))]
        if file.ends_with(".ts") {
            return Err(problem("TypeScript is not part of this build"));
        }
        self.run(|ctx, hooks| {
            let (module, promise) = self.state.declare(ctx, file)?.eval()?;
            promise.finish::<()>()?;
            let found: Value = module.namespace()?.get("default")?;
            hooks
                .get::<_, Function>("load")?
                .call((file, found))
                .map(Events)
        })
    }

    fn create(&mut self, id: u32, file: &str, entity: Entity) -> Result<()> {
        self.run(|ctx, hooks| {
            let entity = self.entity(ctx, hooks, entity)?;
            hooks.get::<_, Function>("create")?.call((id, file, entity))
        })
    }

    fn renew(&mut self, id: u32, file: &str) -> Result<bool> {
        self.run(|_, hooks| hooks.get::<_, Function>("renew")?.call((id, file)))
    }

    fn call(&mut self, id: u32, _: &str, event: Event, arguments: Vec<Var>) -> Result<()> {
        self.run(|ctx, hooks| {
            let mut values = Args::new(ctx.clone(), arguments.len() + 2);
            values.push_arg(id)?;
            values.push_arg(event.name())?;
            for argument in &arguments {
                values.push_arg(to_js(ctx, hooks, argument, false)?)?;
            }
            hooks.get::<_, Function>("call")?.call_arg(values)
        })
    }

    fn steer(&mut self, file: &str, character: Entity) -> Result<()> {
        self.run(|ctx, hooks| {
            let entity = self.entity(ctx, hooks, character)?;
            let dt = self.state.host.dt.get();
            hooks.get::<_, Function>("steer")?.call((file, entity, dt))
        })
    }

    fn answer(&mut self, call: &Call, value: Option<f32>) -> Result<()> {
        let Call::Other(id) = call else {
            return Err(problem("this function is gone"));
        };
        self.run(|_, hooks| hooks.get::<_, Function>("answer")?.call((*id, value)))
    }

    fn forget(&mut self, id: u32) {
        let _ = self.run(|_, hooks| hooks.get::<_, Function>("forget")?.call::<_, ()>((id,)));
    }

    fn reload(&mut self) {
        self.state.version.set(self.state.version.get() + 1);
    }

    fn memory(&self) -> usize {
        self.engine.memory_usage().memory_used_size.max(0) as usize
    }

    fn functions(&self) -> usize {
        self.run(|_, hooks| hooks.get::<_, Function>("functions")?.call(()))
            .unwrap_or(0)
    }

    fn keep_functions(&mut self, used: &BTreeSet<u32>) {
        let used: Vec<u32> = used.iter().copied().collect();
        let _ = self.run(|_, hooks| hooks.get::<_, Function>("keep")?.call::<_, ()>((used,)));
    }
}
