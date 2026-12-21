use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
    rc::Rc,
    sync::{LazyLock, Mutex},
    time::SystemTime,
};

use narcoleptic_ecs::Entity;
use wasmtime::{
    Caller, Config, Engine, Global, Instance, Linker, Memory, Module, Store, StoreLimits,
    StoreLimitsBuilder, Trap, TypedFunc, UpdateDeadline, Val, WasmBacktrace, WasmBacktraceDetails,
};

use crate::{
    core::Op,
    host::Host,
    language::Language,
    problem::{Problem, Result, problem},
    runtime::{Event, Events, Runtime},
    var::{Call, DEEPEST, Var},
    watchdog::{TOO_LONG, Watchdog},
};

const MEMORY: usize = 64 << 20;
const FULL: usize = 60 << 20;

type Known = (PathBuf, SystemTime, u64);

static ENGINE: LazyLock<Engine> = LazyLock::new(|| {
    let mut config = Config::new();
    config
        .epoch_interruption(true)
        .signals_based_traps(false)
        .wasm_backtrace_details(WasmBacktraceDetails::Enable);
    Engine::new(&config).expect("these settings fit together")
});

static MODULES: Mutex<Vec<(Known, Module)>> = Mutex::new(Vec::new());

struct Guest {
    host: Rc<Host>,
    result: Vec<u8>,
    failed: Option<String>,
    limits: StoreLimits,
}

struct Program {
    store: Store<Guest>,
    memory: Memory,
    alloc: TypedFunc<u32, u32>,
    event: TypedFunc<u32, ()>,
    functions: TypedFunc<(), u32>,
    stack: Option<(Global, Val)>,
    classes: BTreeMap<String, Events>,
}

pub struct Compiled {
    language: Language,
    host: Rc<Host>,
    program: RefCell<Option<Program>>,
    watchdog: Watchdog,
}

pub fn program_file(language: Language) -> &'static str {
    match language {
        Language::Cpp => ".narcoleptic/cpp.wasm",
        _ => ".narcoleptic/rust.wasm",
    }
}

fn failed(error: impl std::fmt::Display) -> Problem {
    problem(error.to_string())
}

fn module(path: PathBuf) -> Result<Module> {
    let details = fs::metadata(&path).map_err(failed)?;
    let changed = details.modified().map_err(failed)?;
    let key = (path, changed, details.len());
    let mut modules = MODULES
        .lock()
        .map_err(|_| problem("the programs are not available"))?;
    if let Some((_, module)) = modules.iter().find(|(known, _)| *known == key) {
        return Ok(module.clone());
    }
    let bytes = fs::read(&key.0).map_err(failed)?;
    let module = Module::new(&ENGINE, bytes).map_err(failed)?;
    modules.retain(|(known, _)| known.0 != key.0);
    modules.push((key, module.clone()));
    Ok(module)
}

fn memory(caller: &mut Caller<'_, Guest>) -> wasmtime::Result<Memory> {
    let memory = caller.get_export("memory").and_then(|it| it.into_memory());
    memory.ok_or_else(|| wasmtime::format_err!("the program has no memory"))
}

fn read(caller: &mut Caller<'_, Guest>, start: u32, length: u32) -> wasmtime::Result<Vec<u8>> {
    let memory = memory(caller)?;
    let start = start as usize;
    let part = memory.data(&caller).get(start..start + length as usize);
    Ok(part
        .ok_or_else(|| wasmtime::format_err!("the program used memory it doesn't have"))?
        .to_vec())
}

fn call(mut caller: Caller<'_, Guest>, op: u32, start: u32, length: u32) -> wasmtime::Result<i64> {
    let bytes = read(&mut caller, start, length)?;
    let arguments = Var::read(&mut &bytes[..], DEEPEST);
    let guest = caller.data_mut();
    let result = match (Op::ALL.get(op as usize), arguments) {
        (Some(op), Some(Var::List(arguments))) => guest.host.call(*op, arguments),
        (Some(_), _) => Err(problem("these tables are nested too deeply")),
        (None, _) => Err(problem("there is no such function")),
    };
    guest.result.clear();
    Ok(match result {
        Ok(value) => {
            value.write(&mut guest.result);
            guest.result.len() as i64
        }
        Err(error) => {
            guest.result.extend(error.text.as_bytes());
            -(guest.result.len() as i64) - 1
        }
    })
}

fn take(mut caller: Caller<'_, Guest>, start: u32) -> wasmtime::Result<()> {
    let memory = memory(&mut caller)?;
    let result = std::mem::take(&mut caller.data_mut().result);
    memory.write(&mut caller, start as usize, &result)?;
    caller.data_mut().result = result;
    Ok(())
}

fn fail(mut caller: Caller<'_, Guest>, start: u32, length: u32) -> wasmtime::Result<()> {
    let text = read(&mut caller, start, length)?;
    let text = String::from_utf8_lossy(&text).into_owned();
    caller.data_mut().failed.get_or_insert(text);
    Ok(())
}

impl Compiled {
    pub fn new(language: Language, host: Rc<Host>) -> Self {
        Self {
            language,
            host,
            program: RefCell::default(),
            watchdog: Watchdog::new(|| ENGINE.increment_epoch()),
        }
    }

    fn open(&self) -> Result<Program> {
        let file = program_file(self.language);
        let path = self.host.watch_file(file)?;
        if !path.is_file() {
            return Err(problem(format!(
                "the {} scripts of this project are not built yet",
                self.language.name()
            )));
        }
        let module = module(path)?;
        let guest = Guest {
            host: self.host.clone(),
            result: Vec::new(),
            failed: None,
            limits: StoreLimitsBuilder::new().memory_size(MEMORY).build(),
        };
        let mut store = Store::new(&ENGINE, guest);
        store.limiter(|guest| &mut guest.limits);
        store.set_epoch_deadline(1);
        let watched = self.watchdog.watched();
        store.epoch_deadline_callback(move |_| {
            if watched.is_expired() {
                Err(Trap::Interrupt.into())
            } else {
                Ok(UpdateDeadline::Continue(1))
            }
        });
        let mut linker = Linker::new(&ENGINE);
        linker
            .func_wrap("narcoleptic", "call", call)
            .and_then(|linker| linker.func_wrap("narcoleptic", "take", take))
            .and_then(|linker| linker.func_wrap("narcoleptic", "failed", fail))
            .map_err(failed)?;
        let instance = linker.instantiate(&mut store, &module).map_err(failed)?;
        let stack = instance.get_global(&mut store, "__stack_pointer");
        let stack = stack.map(|stack| (stack, stack.get(&mut store)));
        let memory = instance
            .get_memory(&mut store, "memory")
            .ok_or_else(|| problem("the program has no memory"))?;
        let mut program = Program {
            memory,
            alloc: export(&instance, &mut store, "nl_alloc")?,
            event: export(&instance, &mut store, "nl_event")?,
            functions: export(&instance, &mut store, "nl_functions")?,
            stack,
            classes: BTreeMap::new(),
            store,
        };
        let begin: TypedFunc<(), ()> = export(&instance, &mut program.store, "nl_begin")?;
        let classes: TypedFunc<(), u32> = export(&instance, &mut program.store, "nl_classes")?;
        self.watch(&mut program, |program| {
            begin.call(&mut program.store, ())?;
            let start = classes.call(&mut program.store, ())? as usize;
            let known = program.memory.data(&program.store);
            let found = known.get(start..).and_then(|mut bytes| {
                let (length, rest) = bytes.split_first_chunk::<4>()?;
                bytes = rest.get(..u32::from_le_bytes(*length) as usize)?;
                Var::read(&mut bytes, DEEPEST)
            });
            for class in found.as_ref().and_then(|it| it.list().ok()).unwrap_or(&[]) {
                if let Ok([Var::Text(file), Var::Number(events)]) = class.list() {
                    program.classes.insert(file.clone(), Events(*events as u32));
                }
            }
            Ok(())
        })?;
        Ok(program)
    }

    fn watch<T>(
        &self,
        program: &mut Program,
        run: impl FnOnce(&mut Program) -> wasmtime::Result<T>,
    ) -> Result<T> {
        program.store.data_mut().failed = None;
        let (result, _) = self.watchdog.watch(|| run(program));
        result.map_err(|error| {
            if let Some((stack, start)) = &program.stack {
                let _ = stack.set(&mut program.store, *start);
            }
            let late = matches!(error.downcast_ref(), Some(Trap::Interrupt));
            let full = program.memory.data_size(&program.store) > FULL;
            let said = program.store.data_mut().failed.take();
            let mut problem = explain(self.language, &error, said, late, full);
            problem.fatal = late || full;
            problem
        })
    }

    fn send(&self, kind: u32, arguments: Vec<Var>) -> Result<()> {
        let mut program = self.program.borrow_mut();
        let Some(program) = &mut *program else {
            return Err(problem("the program is not loaded"));
        };
        let mut bytes = Vec::with_capacity(64);
        Var::List(arguments).write(&mut bytes);
        self.watch(program, |program| {
            let start = program.alloc.call(&mut program.store, bytes.len() as u32)?;
            program
                .memory
                .write(&mut program.store, start as usize, &bytes)?;
            program.event.call(&mut program.store, kind)
        })
    }
}

fn export<A: wasmtime::WasmParams, R: wasmtime::WasmResults>(
    instance: &Instance,
    store: &mut Store<Guest>,
    name: &str,
) -> Result<TypedFunc<A, R>> {
    let found = instance.get_typed_func(store, name);
    found.map_err(|_| problem("this program was built for another version of the engine"))
}

fn own_file(file: &str) -> Option<&str> {
    let file = file.trim_start_matches("./");
    let file = file.strip_prefix(".narcoleptic/rust/").unwrap_or(file);
    let kit = file.starts_with(['/', '.']) || file.starts_with("narcoleptic/") || file == "lib.rs";
    (!kit).then_some(file)
}

fn explain(
    language: Language,
    error: &wasmtime::Error,
    said: Option<String>,
    late: bool,
    full: bool,
) -> Problem {
    let ending = format!(".{}", language.ending());
    if let Some(said) = &said
        && !late
        && said.contains(&format!("{ending}:"))
        && !said.starts_with("/")
    {
        return problem(said.clone());
    }
    let mut place = String::new();
    if let Some(trace) = error.downcast_ref::<WasmBacktrace>() {
        let symbols = trace.frames().iter().flat_map(|frame| frame.symbols());
        let found = symbols.into_iter().find_map(|symbol| {
            let file = own_file(symbol.file()?).filter(|file| file.ends_with(&ending))?;
            Some(format!("{file}:{}: ", symbol.line().unwrap_or(0)))
        });
        place = found.unwrap_or_default();
    }
    let text = match error.downcast_ref::<Trap>() {
        _ if late => TOO_LONG.to_owned(),
        _ if said.is_some() => said.unwrap_or_default(),
        _ if full => "not enough memory".to_owned(),
        Some(Trap::StackOverflow) => "too many calls inside each other".to_owned(),
        Some(Trap::MemoryOutOfBounds) => "used memory that doesn't belong to it".to_owned(),
        Some(Trap::IntegerDivisionByZero) => "divided by zero".to_owned(),
        Some(Trap::UnreachableCodeReached) => "this should not happen".to_owned(),
        Some(trap) => trap.to_string(),
        None => error.root_cause().to_string(),
    };
    problem(format!("{place}{text}"))
}

impl Runtime for Compiled {
    fn load(&mut self, file: &str) -> Result<Events> {
        if self.program.borrow().is_none() {
            let program = self.open()?;
            *self.program.borrow_mut() = Some(program);
        }
        let program = self.program.borrow();
        let known = program.as_ref().and_then(|it| it.classes.get(file));
        known.copied().ok_or_else(|| {
            problem(match self.language {
                Language::Cpp => format!("{file} has no SCRIPT(...) line, or is not built yet"),
                _ => format!("{file} has no `impl Script for ...`, or is not built yet"),
            })
        })
    }

    fn create(&mut self, id: u32, file: &str, entity: Entity) -> Result<()> {
        let arguments = vec![f64::from(id).into(), file.to_owned().into(), entity.into()];
        self.send(0, arguments)
    }

    fn renew(&mut self, _: u32, _: &str) -> Result<bool> {
        Ok(false)
    }

    fn call(&mut self, id: u32, _: &str, event: Event, arguments: Vec<Var>) -> Result<()> {
        let mut values = vec![f64::from(id).into(), f64::from(event as u32).into()];
        values.extend(arguments);
        self.send(1, values)
    }

    fn steer(&mut self, file: &str, character: Entity) -> Result<()> {
        let dt = self.host.dt.get();
        let arguments = vec![
            Var::Nil,
            file.to_owned().into(),
            character.into(),
            dt.into(),
        ];
        self.send(2, arguments)
    }

    fn answer(&mut self, call: &Call, value: Option<f32>) -> Result<()> {
        let Call::Other(id) = call else {
            return Err(problem("this function is gone"));
        };
        self.send(3, vec![f64::from(*id).into(), value.into()])
    }

    fn forget(&mut self, id: u32) {
        let _ = self.send(4, vec![f64::from(id).into()]);
    }

    fn reload(&mut self) {
        self.program.borrow_mut().take();
    }

    fn memory(&self) -> usize {
        let program = self.program.borrow();
        program
            .as_ref()
            .map_or(0, |program| program.memory.data_size(&program.store))
    }

    fn functions(&self) -> usize {
        let mut program = self.program.borrow_mut();
        program.as_mut().map_or(0, |program| {
            let count = program.functions.call(&mut program.store, ());
            count.unwrap_or(0) as usize
        })
    }

    fn keep_functions(&mut self, used: &BTreeSet<u32>) {
        let used = used.iter().map(|id| f64::from(*id).into()).collect();
        let _ = self.send(5, used);
    }
}
