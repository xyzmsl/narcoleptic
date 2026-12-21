use std::rc::Rc;

use glam::{Quat, Vec3};
use mlua::{
    Error, Function, Lua, LuaString, MetaMethod, MultiValue, Result, Table, UserData,
    UserDataMethods, UserDataRef, Value as Script, Variadic, Vector,
};
use narcoleptic_ecs::{ComponentInfo, Entity, Shape};

use super::{
    State,
    convert::{element_to_var, from_vector, to_script, to_var, vector},
    input::InputRef,
};
use crate::{
    core::Op,
    host::{Host, Side},
    problem::problem,
    ui,
    var::{Var, rotation},
};

const REMOVED: [&str; 6] = [
    "collectgarbage",
    "gcinfo",
    "getfenv",
    "loadstring",
    "newproxy",
    "setfenv",
];

const LIBRARIES: [&str; 9] = [
    "world", "rotation", "sound", "screen", "ui", "save", "game", "camera", "memory",
];

#[derive(Clone, Copy, PartialEq)]
pub struct Handle(pub Entity);

impl UserData for Handle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("exists", |lua, this, ()| {
            Ok(State::of(lua)?.host.is_there(this.0))
        });
        methods.add_method("position", |lua, this, ()| {
            Ok(vector(State::of(lua)?.host.position(this.0)?))
        });
        methods.add_method("rotation", |lua, this, ()| {
            Ok(Rotation(State::of(lua)?.host.facing(this.0)?))
        });
        methods.add_method("eyes", |lua, this, ()| {
            Ok(vector(State::of(lua)?.host.eyes(this.0)?))
        });
        methods.add_method("input", |lua, this, ()| {
            let known = State::of(lua)?.host.has_input(this.0)?;
            Ok(known.then_some(InputRef(Some(this.0))))
        });
        methods.add_method(
            "send",
            |lua, this, (name, data, player): (String, Script, Option<UserDataRef<Self>>)| {
                let state = State::of(lua)?;
                let data = to_var(&state, &data)?;
                let player = player.map(|player| player.0);
                Ok(state.host.send(this.0, name, &data, player)?)
            },
        );
        methods.add_method("destroy", |lua, this, ()| {
            Ok(State::of(lua)?.host.destroy(this.0)?)
        });
        methods.add_meta_method(MetaMethod::Index, |lua, this, name: LuaString| {
            let state = State::of(lua)?;
            let info = state.host.component(&name.to_str()?)?;
            state.host.check(this.0)?;
            let reference = ComponentRef {
                entity: this.0,
                info,
            };
            match info.shape {
                Shape::Map(_) => Ok(Script::UserData(lua.create_userdata(reference)?)),
                Shape::Struct { .. } if info.has(&state.host.world.borrow(), this.0) => {
                    Ok(Script::UserData(lua.create_userdata(reference)?))
                }
                Shape::Struct { .. } => Ok(Script::Nil),
                _ => to_script(lua, &state, &state.host.get(this.0, info)?, true),
            }
        });
        methods.add_meta_method(
            MetaMethod::NewIndex,
            |lua, this, (name, value): (LuaString, Script)| {
                let state = State::of(lua)?;
                let info = state.host.component(&name.to_str()?)?;
                state.host.check_change(this.0)?;
                Ok(state.host.set(this.0, info, &to_var(&state, &value)?)?)
            },
        );
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: UserDataRef<Self>| {
            Ok(*this == *other)
        });
        methods.add_meta_method(MetaMethod::ToString, |lua, this, ()| {
            Ok(State::of(lua)?.host.describe(this.0))
        });
    }
}

#[derive(Clone, Copy)]
pub struct ComponentRef {
    pub entity: Entity,
    pub info: ComponentInfo,
}

impl ComponentRef {
    pub fn read(&self, host: &Host) -> Result<Var> {
        let name = self.info.name;
        match host.get(self.entity, self.info)? {
            Var::Nil if matches!(self.info.shape, Shape::Map(_)) => {
                Ok(Var::Table(Default::default()))
            }
            Var::Nil => Err(problem(format!("this entity has no {name} any more")).into()),
            value => Ok(value),
        }
    }
}

impl UserData for ComponentRef {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Index, |lua, this, name: LuaString| {
            let state = State::of(lua)?;
            let value = state
                .host
                .get_field(this.entity, this.info, &name.to_str()?)?;
            to_script(lua, &state, &value, true)
        });
        methods.add_meta_method(
            MetaMethod::NewIndex,
            |lua, this, (name, value): (LuaString, Script)| {
                let state = State::of(lua)?;
                state.host.check_change(this.entity)?;
                let value = to_var(&state, &value)?;
                let name = name.to_str()?;
                Ok(state
                    .host
                    .set_field(this.entity, this.info, &name, &value)?)
            },
        );
        methods.add_meta_method(MetaMethod::ToString, |lua, this, ()| {
            let value = this.read(&State::of(lua)?.host)?;
            Ok(format!("{}: {value:?}", this.info.name))
        });
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Rotation(pub Quat);

impl UserData for Rotation {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("inverse", |_, this, ()| Ok(Self(this.0.inverse())));
        methods.add_method("forward", |_, this, ()| Ok(vector(this.0 * Vec3::NEG_Z)));
        methods.add_method(
            "blend",
            |_, this, (other, amount): (UserDataRef<Self>, f32)| {
                Ok(Self(this.0.slerp(other.0, amount.clamp(0.0, 1.0))))
            },
        );
        methods.add_meta_method(MetaMethod::Mul, |lua, this, other: Script| match other {
            Script::Vector(other) => Ok(Script::Vector(vector(this.0 * from_vector(other)))),
            Script::UserData(other) if other.is::<Self>() => {
                let turn = rotation(this.0 * other.borrow::<Self>()?.0)?;
                Ok(Script::UserData(lua.create_userdata(Self(turn))?))
            }
            _ => Err(Error::runtime(
                "a rotation can only be multiplied with a vector or another rotation",
            )),
        });
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: UserDataRef<Self>| {
            Ok(*this == *other)
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| {
            let (axis, angle) = this.0.to_axis_angle();
            Ok(format!(
                "{:.1} degrees around {axis:.2}",
                angle.to_degrees()
            ))
        });
    }
}

struct Memory;

impl UserData for Memory {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Index, |lua, _, name: LuaString| {
            let state = State::of(lua)?;
            let value = state.host.recall(&name.to_str()?);
            to_script(lua, &state, &value, true)
        });
        methods.add_meta_method(
            MetaMethod::NewIndex,
            |lua, _, (name, value): (LuaString, Script)| {
                let state = State::of(lua)?;
                let value = to_var(&state, &value)?;
                Ok(state.host.remember(name.to_str()?.to_owned(), value)?)
            },
        );
    }
}

fn function(lua: &Lua, op: Op) -> Result<Function> {
    lua.create_function(move |lua, arguments: MultiValue| {
        let state = State::of(lua)?;
        let arguments = arguments
            .iter()
            .map(|argument| match op {
                Op::ShowPanel => element_to_var(&state, argument),
                _ => to_var(&state, argument),
            })
            .collect::<Result<_>>()?;
        let result = state.host.call(op, arguments)?;
        match (op, &result) {
            (Op::ReadSave, Var::List(parts)) => parts
                .iter()
                .map(|part| to_script(lua, &state, part, false))
                .collect(),
            _ => Ok(MultiValue::from_vec(vec![to_script(
                lua, &state, &result, false,
            )?])),
        }
    })
}

pub fn install(lua: &Lua, state: &Rc<State>) -> Result<()> {
    lua.set_app_data(state.clone());
    let side = state.host.side;
    let globals = lua.globals();
    for name in REMOVED {
        globals.raw_set(name, Script::Nil)?;
    }
    lua.load("math.randomseed(1)").exec()?;
    globals.raw_set("print", lua.create_function(print)?)?;
    globals.raw_set(
        "require",
        lua.create_function(|lua, name: String| State::of(lua)?.require(lua, &name))?,
    )?;
    for library in LIBRARIES {
        let table = lua.create_table()?;
        for op in Op::ALL {
            if let Some((of, name)) = op.name().split_once('.')
                && of == library
            {
                table.raw_set(name, function(lua, *op)?)?;
            }
        }
        match library {
            "rotation" => table.raw_set("identity", Rotation(Quat::IDENTITY))?,
            "game" => table.raw_set("memory", Memory)?,
            "ui" => elements(lua, &table)?,
            "memory" => continue,
            _ => {}
        }
        globals.raw_set(library, table)?;
    }
    if side == Side::Client {
        globals.raw_set("input", InputRef(None))?;
    }
    if side == Side::Movement {
        let math: Table = globals.raw_get("math")?;
        for name in ["random", "randomseed"] {
            math.raw_set(name, Script::Nil)?;
        }
    }
    lua.sandbox(true)
}

fn elements(lua: &Lua, table: &Table) -> Result<()> {
    for kind in ui::KINDS {
        let make = lua.create_function(move |lua, arguments: MultiValue| {
            let mut arguments = arguments.into_iter();
            let element = lua.create_table()?;
            element.raw_set("kind", kind)?;
            match kind {
                "column" | "row" | "grid" | "stack" => {}
                "button" | "slider" => {
                    element.raw_set("value", arguments.next())?;
                    let name = if kind == "button" {
                        "clicked"
                    } else {
                        "changed"
                    };
                    element.raw_set(name, arguments.next())?;
                }
                _ => element.raw_set("value", arguments.next())?,
            }
            match arguments.next() {
                None | Some(Script::Nil) => {}
                Some(Script::Table(more)) => {
                    for pair in more.pairs::<Script, Script>() {
                        let (key, value) = pair?;
                        element.raw_set(key, value)?;
                    }
                }
                Some(other) => {
                    return Err(Error::runtime(format!(
                        "ui.{kind} expected a table, found {}",
                        other.type_name()
                    )));
                }
            }
            Ok(element)
        })?;
        table.raw_set(kind, make)?;
    }
    Ok(())
}

pub fn movement(lua: &Lua) -> Result<Table> {
    let table = lua.create_table()?;
    table.raw_set(
        "walk",
        lua.create_function(|lua, (this, wanted, acceleration): (Table, Vector, f32)| {
            let velocity = from_vector(this.raw_get("velocity")?);
            let host = &State::of(lua)?.host;
            let velocity = host.walk(velocity, from_vector(wanted), acceleration);
            this.raw_set("velocity", vector(velocity))
        })?,
    )?;
    table.raw_set(
        "fall",
        lua.create_function(|lua, (this, scale): (Table, Option<f32>)| {
            let velocity = from_vector(this.raw_get("velocity")?);
            let host = &State::of(lua)?.host;
            let velocity = host.fall(velocity, this.raw_get("grounded")?, scale);
            this.raw_set("velocity", vector(velocity))
        })?,
    )?;
    table.raw_set(
        "jump",
        lua.create_function(|lua, (this, height): (Table, f32)| {
            let mut velocity = from_vector(this.raw_get("velocity")?);
            velocity.y = State::of(lua)?.host.jump(height);
            this.raw_set("grounded", false)?;
            this.raw_set("velocity", vector(velocity))
        })?,
    )?;
    table.raw_set(
        "turn",
        lua.create_function(
            |lua, (this, direction, speed): (Table, Vector, Option<f32>)| {
                let now = this.raw_get::<UserDataRef<Rotation>>("rotation")?.0;
                let host = &State::of(lua)?.host;
                let turn = host.turn(now, from_vector(direction), speed)?;
                this.raw_set("rotation", Rotation(turn))
            },
        )?,
    )?;
    Ok(table)
}

fn print(lua: &Lua, values: Variadic<Script>) -> Result<()> {
    let text: Vec<String> = values
        .iter()
        .map(|value| value.to_string())
        .collect::<Result<_>>()?;
    let place = lua.inspect_stack(1, |frame| {
        let file = frame.source().short_src.map(|file| file.into_owned());
        let line = frame.current_line().unwrap_or(0);
        format!("{}:{line}", file.unwrap_or_default())
    });
    let place = place.unwrap_or_default();
    log::info!("{place}: {}", text.join(" "));
    Ok(())
}
