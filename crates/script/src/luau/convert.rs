use std::collections::BTreeMap;

use glam::Vec3;
use mlua::{Error, Lua, Result, Table, Value as Script, Vector};

use super::{
    State,
    api::{ComponentRef, Handle, Rotation},
};
use crate::{
    problem::{Problem, problem},
    var::{Call, DEEPEST, MOST_ITEMS, Var},
};

const MIXED: &str = "a table has to be either a list or use only text as keys";

impl From<Problem> for Error {
    fn from(problem: Problem) -> Self {
        Self::runtime(problem.text)
    }
}

pub fn vector(value: Vec3) -> Vector {
    Vector::new(value.x, value.y, value.z)
}

pub fn from_vector(value: Vector) -> Vec3 {
    Vec3::new(value.x(), value.y(), value.z())
}

pub fn to_script(lua: &Lua, state: &State, var: &Var, fixed: bool) -> Result<Script> {
    Ok(match var {
        Var::Nil | Var::Function(Call::Other(_)) => Script::Nil,
        Var::Bool(value) => Script::Boolean(*value),
        Var::Number(value) => Script::Number(*value),
        Var::Text(text) => Script::String(lua.create_string(text)?),
        Var::Vector(value) => Script::Vector(vector(*value)),
        Var::Rotation(value) => Script::UserData(lua.create_userdata(Rotation(*value))?),
        Var::Entity(entity) => state.handle(lua, *entity)?,
        Var::Function(Call::Luau(function)) => Script::Function(function.clone()),
        Var::List(items) => {
            let table = lua.create_table_with_capacity(items.len(), 0)?;
            for (i, item) in items.iter().enumerate() {
                table.raw_set(i + 1, to_script(lua, state, item, fixed)?)?;
            }
            table.set_readonly(fixed);
            Script::Table(table)
        }
        Var::Table(items) => {
            let table = lua.create_table_with_capacity(0, items.len())?;
            for (name, item) in items {
                table.raw_set(name.as_str(), to_script(lua, state, item, fixed)?)?;
            }
            table.set_readonly(fixed);
            Script::Table(table)
        }
    })
}

pub fn to_var(state: &State, value: &Script) -> Result<Var> {
    read(state, value, DEEPEST, &mut { MOST_ITEMS }, false)
}

pub fn element_to_var(state: &State, value: &Script) -> Result<Var> {
    read(state, value, DEEPEST, &mut { MOST_ITEMS }, true)
}

fn read(
    state: &State,
    value: &Script,
    deeper: usize,
    left: &mut usize,
    element: bool,
) -> Result<Var> {
    *left = left
        .checked_sub(1)
        .ok_or_else(|| Error::runtime("this is too much at once"))?;
    Ok(match value {
        Script::Nil => Var::Nil,
        Script::Boolean(value) => Var::Bool(*value),
        Script::Number(value) => Var::Number(*value),
        Script::Integer(value) => Var::Number(*value as f64),
        Script::String(text) => Var::Text(text.to_str()?.to_owned()),
        Script::Vector(value) => Var::Vector(from_vector(*value)),
        Script::Function(function) => Var::Function(Call::Luau(function.clone())),
        Script::UserData(data) => {
            if let Ok(handle) = data.borrow::<Handle>() {
                Var::Entity(handle.0)
            } else if let Ok(rotation) = data.borrow::<Rotation>() {
                Var::Rotation(rotation.0)
            } else if let Ok(component) = data.borrow::<ComponentRef>() {
                component.read(&state.host)?
            } else {
                return Err(Error::runtime("this can't be used as a value"));
            }
        }
        Script::Table(table) => {
            let deeper = deeper
                .checked_sub(1)
                .ok_or_else(|| Error::runtime("these tables are nested too deeply"))?;
            read_table(state, table, deeper, left, element)?
        }
        other => return Err(problem(format!("a {} is no value", other.type_name())).into()),
    })
}

fn read_table(
    state: &State,
    table: &Table,
    deeper: usize,
    left: &mut usize,
    element: bool,
) -> Result<Var> {
    let mut items = BTreeMap::new();
    let mut listed = BTreeMap::new();
    for pair in table.pairs::<Script, Script>() {
        let (key, item) = pair?;
        let item = read(state, &item, deeper, left, element)?;
        match key {
            Script::String(key) => {
                items.insert(key.to_str()?.to_owned(), item);
            }
            Script::Integer(place) => {
                listed.insert(place, item);
            }
            Script::Number(place) if place.fract() == 0.0 => {
                listed.insert(place as i64, item);
            }
            _ => return Err(Error::runtime(MIXED)),
        }
    }
    if element && items.contains_key("kind") {
        items.insert(
            "children".to_owned(),
            Var::List(listed.into_values().collect()),
        );
        return Ok(Var::Table(items));
    }
    if listed.is_empty() {
        return Ok(Var::Table(items));
    }
    let gapless = listed.keys().copied().eq(1..=listed.len() as i64);
    if !items.is_empty() || !gapless {
        return Err(Error::runtime(MIXED));
    }
    Ok(Var::List(listed.into_values().collect()))
}
