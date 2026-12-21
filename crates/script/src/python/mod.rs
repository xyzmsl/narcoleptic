#[cfg(all(windows, target_env = "gnu"))]
mod unused;

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

use glam::{Quat, Vec3};
use narcoleptic_ecs::Entity;
use rustpython_vm::{
    AsObject, Interpreter, PyObjectRef, PyResult, VirtualMachine,
    builtins::{PyBaseExceptionRef, PyDict, PyDictRef, PyFloat, PyInt, PyList, PyStr, PyTuple},
    compiler::Mode,
    function::{FuncArgs, PosArgs},
    signal::user_signal_channel,
};

use crate::{
    core::Op,
    host::{Host, Side},
    problem::{Problem, Result, problem},
    runtime::{Event, Events, Runtime},
    var::{Call, DEEPEST, MOST_ITEMS, Var},
    watchdog::{TOO_LONG, Watchdog},
};

const PRELUDE: &str = include_str!("prelude.py");
const PRELUDE_NAME: &str = "narcoleptic";
const DEEPEST_CALLS: usize = 200;
const LARGEST_WHOLE: f64 = 9e15;

struct Hooks {
    vector: PyObjectRef,
    rotation: PyObjectRef,
    entity: PyObjectRef,
    part: PyObjectRef,
    error: PyObjectRef,
    load: PyObjectRef,
    create: PyObjectRef,
    renew: PyObjectRef,
    steer: PyObjectRef,
    forget: PyObjectRef,
}

struct State {
    host: Rc<Host>,
    hooks: RefCell<Option<Rc<Hooks>>>,
    functions: RefCell<BTreeMap<u32, PyObjectRef>>,
    next: Cell<u32>,
}

impl State {
    fn hooks(&self, vm: &VirtualMachine) -> PyResult<Rc<Hooks>> {
        let hooks = self.hooks.borrow().clone();
        hooks.ok_or_else(|| vm.new_runtime_error("this is not available here".to_owned()))
    }

    fn throw(&self, vm: &VirtualMachine, problem: &Problem) -> PyBaseExceptionRef {
        let made = self
            .hooks(vm)
            .and_then(|hooks| hooks.error.call((problem.text.clone(),), vm));
        match made.map(|made| made.downcast()) {
            Ok(Ok(error)) => error,
            Ok(Err(_)) => vm.new_runtime_error(problem.text.clone()),
            Err(error) => error,
        }
    }

    fn call(&self, vm: &VirtualMachine, arguments: FuncArgs) -> PyResult {
        let mut arguments = arguments.args.into_iter();
        let op = arguments.next().and_then(|op| {
            let op: usize = op.downcast_ref::<PyInt>()?.try_to_primitive(vm).ok()?;
            Op::ALL.get(op).copied()
        });
        let Some(op) = op else {
            return Err(vm.new_runtime_error("there is no such function".to_owned()));
        };
        let hooks = self.hooks(vm)?;
        let mut left = MOST_ITEMS;
        let arguments = arguments
            .map(|argument| self.read(vm, &hooks, &argument, DEEPEST, &mut left))
            .collect::<PyResult<_>>()?;
        let result = self.host.call(op, arguments);
        make(vm, &hooks, &result.map_err(|error| self.throw(vm, &error))?)
    }

    fn read(
        &self,
        vm: &VirtualMachine,
        hooks: &Hooks,
        value: &PyObjectRef,
        deeper: usize,
        left: &mut usize,
    ) -> PyResult<Var> {
        let fail = |text: &str| self.throw(vm, &problem(text));
        *left = left
            .checked_sub(1)
            .ok_or_else(|| fail("this is too much at once"))?;
        if vm.is_none(value) {
            return Ok(Var::Nil);
        }
        if value.is(&vm.ctx.true_value) || value.is(&vm.ctx.false_value) {
            return Ok(Var::Bool(value.is(&vm.ctx.true_value)));
        }
        if let Some(value) = value.downcast_ref::<PyFloat>() {
            return Ok(Var::Number(value.to_f64()));
        }
        if let Some(value) = value.downcast_ref::<PyInt>() {
            let number: i64 = value
                .try_to_primitive(vm)
                .map_err(|_| fail("this number is too large"))?;
            return Ok(Var::Number(number as f64));
        }
        if let Some(text) = value.downcast_ref::<PyStr>() {
            return Ok(Var::Text(text.to_string_lossy().into_owned()));
        }
        let deeper = deeper
            .checked_sub(1)
            .ok_or_else(|| fail("these tables are nested too deeply"))?;
        if let Some(items) = value.downcast_ref::<PyTuple>() {
            let class = value.class();
            if class.is(&hooks.vector) || class.is(&hooks.rotation) {
                let mut parts = [0.0; 4];
                for (slot, part) in parts.iter_mut().zip(items.as_slice()) {
                    let part = part.downcast_ref::<PyFloat>();
                    *slot = part.map_or(0.0, |part| part.to_f64() as f32);
                }
                return Ok(if class.is(&hooks.vector) {
                    Vec3::new(parts[0], parts[1], parts[2]).into()
                } else {
                    Quat::from_array(parts).into()
                });
            }
            let items = items.as_slice().iter();
            let items = items.map(|item| self.read(vm, hooks, item, deeper, left));
            return Ok(Var::List(items.collect::<PyResult<_>>()?));
        }
        if let Some(items) = value.downcast_ref::<PyList>() {
            let items = items.borrow_vec().to_vec();
            let items = items
                .iter()
                .map(|item| self.read(vm, hooks, item, deeper, left));
            return Ok(Var::List(items.collect::<PyResult<_>>()?));
        }
        if let Some(items) = value.downcast_ref::<PyDict>() {
            let mut table = BTreeMap::new();
            for (name, item) in items.items_vec() {
                let Some(name) = name.downcast_ref::<PyStr>() else {
                    return Err(fail("a dict can only use text as keys"));
                };
                let item = self.read(vm, hooks, &item, deeper, left)?;
                if item != Var::Nil {
                    table.insert(name.to_string_lossy().into_owned(), item);
                }
            }
            return Ok(Var::Table(table));
        }
        if value.class().is(&hooks.entity) {
            return Ok(entity(vm, value)?.into());
        }
        if value.class().is(&hooks.part) {
            let entity = entity(vm, &value.get_attr("_entity", vm)?)?;
            let name = value.get_attr("_name", vm)?.str(vm)?;
            let name = name.to_string_lossy();
            let found = self
                .host
                .component(&name)
                .and_then(|info| self.host.get(entity, info));
            return match found.map_err(|error| self.throw(vm, &error))? {
                Var::Nil => Err(fail(&format!("this entity has no {name} any more"))),
                value => Ok(value),
            };
        }
        if value.is_callable() {
            let id = self.next.get() + 1;
            self.next.set(id);
            self.functions.borrow_mut().insert(id, value.clone());
            return Ok(Var::Function(Call::Other(id)));
        }
        Err(fail(&format!("a {} is no value", value.class().name())))
    }

    fn run_file(&self, vm: &VirtualMachine, file: &str, globals: PyDictRef) -> PyResult<()> {
        let text = self.host.read_file(file);
        let text = text.map_err(|error| self.throw(vm, &error))?;
        run(vm, &text, file, globals)
    }
}

fn entity(vm: &VirtualMachine, value: &PyObjectRef) -> PyResult<Entity> {
    let bits = value.get_attr("_bits", vm)?;
    let bits = bits.downcast_ref::<PyInt>();
    let bits = bits.map_or(Ok(0), |bits| bits.try_to_primitive(vm))?;
    Ok(Entity::from_bits(bits))
}

fn make(vm: &VirtualMachine, hooks: &Hooks, var: &Var) -> PyResult {
    let ctx = &vm.ctx;
    Ok(match var {
        Var::Nil | Var::Function(_) => ctx.none(),
        Var::Bool(value) => ctx.new_bool(*value).into(),
        Var::Number(value) if value.fract() == 0.0 && value.abs() < LARGEST_WHOLE => {
            ctx.new_int(*value as i64).into()
        }
        Var::Number(value) => ctx.new_float(*value).into(),
        Var::Text(text) => ctx.new_str(text.as_str()).into(),
        Var::Vector(value) => {
            let [x, y, z] = value.to_array().map(f64::from);
            hooks.vector.call((x, y, z), vm)?
        }
        Var::Rotation(value) => {
            let [x, y, z, w] = value.to_array().map(f64::from);
            hooks.rotation.call((x, y, z, w), vm)?
        }
        Var::Entity(entity) => hooks.entity.call((entity.to_bits(),), vm)?,
        Var::List(items) => {
            let items = items.iter().map(|item| make(vm, hooks, item));
            ctx.new_list(items.collect::<PyResult<_>>()?).into()
        }
        Var::Table(items) => {
            let table = ctx.new_dict();
            for (name, item) in items {
                table.set_item(name.as_str(), make(vm, hooks, item)?, vm)?;
            }
            table.into()
        }
    })
}

fn run(vm: &VirtualMachine, text: &str, file: &str, globals: PyDictRef) -> PyResult<()> {
    use rustpython_vm::{convert::ToPyException, scope::Scope, vm::VmCompileError};
    let code = vm.compile(text, Mode::Exec, file);
    let code = code.map_err(|error| match error {
        VmCompileError::Compile(error) => (error, Some(text)).to_pyexception(vm),
        VmCompileError::Warning(_) => vm.new_value_error("this can't be compiled".to_owned()),
    })?;
    vm.run_code_obj(code, Scope::with_builtins(None, globals, vm))?;
    Ok(())
}

pub struct Python {
    classes: BTreeMap<String, PyObjectRef>,
    instances: BTreeMap<u32, PyObjectRef>,
    state: Rc<State>,
    watchdog: Watchdog,
    interpreter: Interpreter,
}

impl Drop for Python {
    fn drop(&mut self) {
        self.interpreter.enter(|_| {
            self.instances.clear();
            self.classes.clear();
            self.state.functions.borrow_mut().clear();
            self.state.hooks.borrow_mut().take();
        });
    }
}

impl Python {
    pub fn new(host: Rc<Host>) -> Result<Self> {
        let (alarm, signals) = user_signal_channel();
        let interpreter = Interpreter::with_init(Default::default(), |vm| {
            vm.set_user_signal_channel(signals);
        });
        let side = match host.side {
            Side::Server => "server",
            Side::Client => "client",
            Side::Movement => "movement",
        };
        let state = Rc::new(State {
            host,
            hooks: RefCell::default(),
            functions: RefCell::default(),
            next: Cell::default(),
        });
        let watchdog = Watchdog::with_alarm(move |watched| {
            let watched = watched.clone();
            let _ = alarm.send(Box::new(move |vm| {
                if watched.is_expired() {
                    Err(vm.new_runtime_error(TOO_LONG.to_owned()))
                } else {
                    Ok(())
                }
            }));
        });
        interpreter.enter(|vm| {
            vm.recursion_limit.set(DEEPEST_CALLS);
            let globals = vm.ctx.new_dict();
            let prepared = (|| {
                let ops = Op::ALL.iter().map(|op| vm.ctx.new_str(op.name()).into());
                let set = |name: &str, value: PyObjectRef| globals.set_item(name, value, vm);
                set("_ops", vm.ctx.new_list(ops.collect()).into())?;
                set("_side", vm.ctx.new_str(side).into())?;
                set("__name__", vm.ctx.new_str(PRELUDE_NAME).into())?;
                let caller = state.clone();
                let call = vm
                    .new_function("_nl", move |arguments: FuncArgs, vm: &VirtualMachine| {
                        caller.call(vm, arguments)
                    });
                set("_nl", call.into())?;
                let runner = state.clone();
                let run_file = vm.new_function(
                    "_run",
                    move |file: String, globals: PyDictRef, vm: &VirtualMachine| {
                        runner.run_file(vm, &file, globals)
                    },
                );
                set("_run", run_file.into())?;
                let host = state.host.clone();
                let exists = vm.new_function("_exists", move |file: String| {
                    host.assets.path(&file).is_ok_and(|path| path.is_file())
                });
                set("_exists", exists.into())?;
                run(vm, PRELUDE, PRELUDE_NAME, globals.clone())?;
                let get = |name: &str| globals.get_item(name, vm);
                *state.hooks.borrow_mut() = Some(Rc::new(Hooks {
                    vector: get("Vector")?,
                    rotation: get("Rotation")?,
                    entity: get("Entity")?,
                    part: get("Part")?,
                    error: get("ScriptError")?,
                    load: get("_load_class")?,
                    create: get("_create")?,
                    renew: get("_renew")?,
                    steer: get("_steer")?,
                    forget: get("_forget_modules")?,
                }));
                Ok(())
            })();
            prepared.map_err(|error| explain(vm, &error))
        })?;
        Ok(Self {
            classes: BTreeMap::new(),
            instances: BTreeMap::new(),
            state,
            watchdog,
            interpreter,
        })
    }

    fn run<T>(&self, run: impl FnOnce(&VirtualMachine, &Hooks) -> PyResult<T>) -> Result<T> {
        let (result, late) = self.watchdog.watch(|| {
            self.interpreter.enter(|vm| {
                let hooks = self.state.hooks(vm);
                hooks
                    .and_then(|hooks| run(vm, &hooks))
                    .map_err(|error| explain(vm, &error))
            })
        });
        result.map_err(|mut error| {
            error.text = error
                .text
                .replace(&format!("RuntimeError: {TOO_LONG}"), TOO_LONG);
            error.fatal = late;
            error
        })
    }

    fn class(&self, vm: &VirtualMachine, file: &str) -> PyResult<PyObjectRef> {
        self.classes
            .get(file)
            .cloned()
            .ok_or_else(|| vm.new_runtime_error(format!("{file} is not loaded")))
    }
}

fn explain(vm: &VirtualMachine, error: &PyBaseExceptionRef) -> Problem {
    let mut trace = String::new();
    let _ = vm.write_exception(&mut trace, error);
    let place = trace.lines().rev().find_map(|line| {
        let (file, rest) = line
            .trim()
            .strip_prefix("File \"")?
            .split_once("\", line ")?;
        let line = rest.split(',').next()?;
        file.ends_with(".py").then(|| format!("{file}:{line}: "))
    });
    let text = error.as_object().str(vm);
    let text = text.map_or(String::new(), |text| text.to_string_lossy().into_owned());
    let class = error.class().name().to_string();
    let text = match class.as_str() {
        "ScriptError" => text,
        "SyntaxError" | "IndentationError" | "TabError" => {
            text.split(" (").next().unwrap_or(&text).to_owned()
        }
        _ if text.is_empty() => class,
        _ => format!("{class}: {text}"),
    };
    problem(format!("{}{text}", place.unwrap_or_default()))
}

impl Runtime for Python {
    fn load(&mut self, file: &str) -> Result<Events> {
        let (class, events) = self.run(|vm, hooks| {
            let found = hooks.load.call((file.to_owned(),), vm)?;
            let found = found.downcast_ref::<PyTuple>().map(|pair| pair.as_slice());
            let Some([class, events]) = found else {
                return Err(vm.new_runtime_error("nothing was found".to_owned()));
            };
            let events = events.downcast_ref::<PyInt>();
            let events = events.map_or(Ok(0), |events| events.try_to_primitive(vm))?;
            Ok((class.clone(), Events(events)))
        })?;
        self.classes.insert(file.to_owned(), class);
        Ok(events)
    }

    fn create(&mut self, id: u32, file: &str, entity: Entity) -> Result<()> {
        let made = self.run(|vm, hooks| {
            let entity = make(vm, hooks, &entity.into())?;
            hooks.create.call((self.class(vm, file)?, entity), vm)
        })?;
        self.instances.insert(id, made);
        Ok(())
    }

    fn renew(&mut self, id: u32, file: &str) -> Result<bool> {
        let Some(known) = self.instances.get(&id).cloned() else {
            return Ok(false);
        };
        self.run(|vm, hooks| hooks.renew.call((known, self.class(vm, file)?), vm))?;
        Ok(true)
    }

    fn call(&mut self, id: u32, _: &str, event: Event, arguments: Vec<Var>) -> Result<()> {
        let Some(known) = self.instances.get(&id) else {
            return Ok(());
        };
        self.run(|vm, hooks| {
            let values = arguments.iter().map(|value| make(vm, hooks, value));
            let values = PosArgs::new(values.collect::<PyResult<Vec<_>>>()?);
            known.get_attr(event.name(), vm)?.call(values, vm)?;
            Ok(())
        })
    }

    fn steer(&mut self, file: &str, character: Entity) -> Result<()> {
        self.run(|vm, hooks| {
            let entity = make(vm, hooks, &character.into())?;
            let dt = f64::from(self.state.host.dt.get());
            hooks.steer.call((self.class(vm, file)?, entity, dt), vm)?;
            Ok(())
        })
    }

    fn answer(&mut self, call: &Call, value: Option<f32>) -> Result<()> {
        let known = match call {
            Call::Other(id) => self.state.functions.borrow().get(id).cloned(),
            Call::Luau(_) => None,
        };
        let known = known.ok_or_else(|| problem("this function is gone"))?;
        self.run(|vm, _| {
            match value {
                Some(value) => known.call((f64::from(value),), vm)?,
                None => known.call((), vm)?,
            };
            Ok(())
        })
    }

    fn forget(&mut self, id: u32) {
        let known = self.instances.remove(&id);
        self.interpreter.enter(|_| drop(known));
    }

    fn reload(&mut self) {
        let _ = self.run(|vm, hooks| hooks.forget.call((), vm));
    }

    fn memory(&self) -> usize {
        0
    }

    fn functions(&self) -> usize {
        self.state.functions.borrow().len()
    }

    fn keep_functions(&mut self, used: &BTreeSet<u32>) {
        let mut functions = self.state.functions.borrow_mut();
        self.interpreter
            .enter(|_| functions.retain(|id, _| used.contains(id)));
    }
}
