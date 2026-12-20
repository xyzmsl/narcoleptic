use std::collections::BTreeMap;

use glam::Vec3;
use mlua::{Error, Lua, Result, Table, Value as Script};
use narcoleptic_ecs::Entity;
use narcoleptic_scene::Datum;
use serde::{Deserialize, Serialize};

use crate::{
    api::Handle,
    convert::{from_vector, vector},
    host::Host,
};

const DEEPEST: usize = 16;
const MOST_ITEMS: usize = 10_000;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub enum Note {
    #[default]
    Nil,
    Bool(bool),
    Number(f64),
    Text(String),
    Vector(Vec3),
    Entity(u64),
    List(Vec<Note>),
    Table(BTreeMap<String, Note>),
}

impl Note {
    pub fn from_script(value: &Script) -> Result<Self> {
        let mut left = MOST_ITEMS;
        Self::read_script(value, DEEPEST, &mut left)
    }

    fn read_script(value: &Script, deeper: usize, left: &mut usize) -> Result<Self> {
        *left = left
            .checked_sub(1)
            .ok_or_else(|| Error::runtime("this is too much at once"))?;
        Ok(match value {
            Script::Nil => Self::Nil,
            Script::Boolean(value) => Self::Bool(*value),
            Script::Number(value) => Self::Number(*value),
            Script::Integer(value) => Self::Number(*value as f64),
            Script::String(text) => Self::Text(text.to_str()?.to_owned()),
            Script::Vector(value) => Self::Vector(from_vector(*value)),
            Script::UserData(data) if data.is::<Handle>() => {
                Self::Entity(data.borrow::<Handle>()?.0.to_bits())
            }
            Script::Table(table) => {
                let deeper = deeper
                    .checked_sub(1)
                    .ok_or_else(|| Error::runtime("these tables are nested too deeply"))?;
                let length = table.raw_len();
                if length > 0 {
                    let mut items = Vec::new();
                    for item in table.sequence_values::<Script>() {
                        items.push(Self::read_script(&item?, deeper, left)?);
                    }
                    if table.pairs::<Script, Script>().count() != items.len() {
                        return Err(Error::runtime(
                            "a table has to be either a list or use only text as keys",
                        ));
                    }
                    return Ok(Self::List(items));
                }
                let mut items = BTreeMap::new();
                for pair in table.pairs::<Script, Script>() {
                    let (key, item) = pair?;
                    let Script::String(key) = key else {
                        return Err(Error::runtime(
                            "a table has to be either a list or use only text as keys",
                        ));
                    };
                    let item = Self::read_script(&item, deeper, left)?;
                    items.insert(key.to_str()?.to_owned(), item);
                }
                Self::Table(items)
            }
            other => {
                return Err(Error::runtime(format!(
                    "a {} can't be sent or saved",
                    other.type_name()
                )));
            }
        })
    }

    pub fn to_script(&self, lua: &Lua, host: &Host) -> Result<Script> {
        Ok(match self {
            Self::Nil => Script::Nil,
            Self::Bool(value) => Script::Boolean(*value),
            Self::Number(value) => Script::Number(*value),
            Self::Text(text) => Script::String(lua.create_string(text)?),
            Self::Vector(value) => Script::Vector(vector(*value)),
            Self::Entity(bits) => {
                let entity = Entity::from_bits(*bits);
                if !host.world.borrow().contains(entity) {
                    return Ok(Script::Nil);
                }
                host.handle(lua, entity)?
            }
            Self::List(items) => {
                let table = lua.create_table_with_capacity(items.len(), 0)?;
                for (i, item) in items.iter().enumerate() {
                    table.raw_set(i + 1, item.to_script(lua, host)?)?;
                }
                Script::Table(table)
            }
            Self::Table(items) => {
                let table = lua.create_table_with_capacity(0, items.len())?;
                for (name, item) in items {
                    table.raw_set(name.as_str(), item.to_script(lua, host)?)?;
                }
                Script::Table(table)
            }
        })
    }

    pub fn map_entities(&mut self, change: &mut impl FnMut(Entity) -> Option<Entity>) {
        match self {
            Self::Entity(bits) => {
                let changed = change(Entity::from_bits(*bits)).unwrap_or(Entity::NONE);
                *bits = changed.to_bits();
            }
            Self::List(items) => items.iter_mut().for_each(|item| item.map_entities(change)),
            Self::Table(items) => items
                .values_mut()
                .for_each(|item| item.map_entities(change)),
            _ => {}
        }
    }

    pub fn mentions_entities(&self) -> bool {
        match self {
            Self::Entity(_) => true,
            Self::List(items) => items.iter().any(Self::mentions_entities),
            Self::Table(items) => items.values().any(Self::mentions_entities),
            _ => false,
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        self.write(&mut out);
        out
    }

    fn write(&self, out: &mut Vec<u8>) {
        let length = |out: &mut Vec<u8>, length: usize| {
            out.extend((length as u32).to_le_bytes());
        };
        let text = |out: &mut Vec<u8>, text: &str| {
            length(out, text.len());
            out.extend(text.as_bytes());
        };
        match self {
            Self::Nil => out.push(0),
            Self::Bool(value) => out.extend([1, u8::from(*value)]),
            Self::Number(value) => {
                out.push(2);
                out.extend(value.to_le_bytes());
            }
            Self::Text(value) => {
                out.push(3);
                text(out, value);
            }
            Self::Vector(value) => {
                out.push(4);
                for number in value.to_array() {
                    out.extend(number.to_le_bytes());
                }
            }
            Self::Entity(bits) => {
                out.push(5);
                out.extend(bits.to_le_bytes());
            }
            Self::List(items) => {
                out.push(6);
                length(out, items.len());
                items.iter().for_each(|item| item.write(out));
            }
            Self::Table(items) => {
                out.push(7);
                length(out, items.len());
                for (name, item) in items {
                    text(out, name);
                    item.write(out);
                }
            }
        }
    }

    pub fn decode(mut bytes: &[u8]) -> Option<Self> {
        let note = Self::read(&mut bytes, DEEPEST)?;
        bytes.is_empty().then_some(note)
    }

    fn read(bytes: &mut &[u8], deeper: usize) -> Option<Self> {
        fn take<const N: usize>(bytes: &mut &[u8]) -> Option<[u8; N]> {
            let (first, rest) = bytes.split_first_chunk::<N>()?;
            *bytes = rest;
            Some(*first)
        }
        fn length(bytes: &mut &[u8]) -> Option<usize> {
            let length = u32::from_le_bytes(take(bytes)?) as usize;
            (length <= bytes.len()).then_some(length)
        }
        fn text(bytes: &mut &[u8]) -> Option<String> {
            let length = length(bytes)?;
            let (text, rest) = bytes.split_at(length);
            *bytes = rest;
            String::from_utf8(text.to_vec()).ok()
        }
        let [kind] = take(bytes)?;
        Some(match kind {
            0 => Self::Nil,
            1 => Self::Bool(take::<1>(bytes)? != [0]),
            2 => Self::Number(f64::from_le_bytes(take(bytes)?)),
            3 => Self::Text(text(bytes)?),
            4 => {
                let mut numbers = [0.0; 3];
                for number in &mut numbers {
                    *number = f32::from_le_bytes(take(bytes)?);
                }
                Self::Vector(Vec3::from_array(numbers))
            }
            5 => Self::Entity(u64::from_le_bytes(take(bytes)?)),
            6 | 7 => {
                let deeper = deeper.checked_sub(1)?;
                let count = length(bytes)?;
                if kind == 6 {
                    let items = (0..count).map(|_| Self::read(bytes, deeper));
                    return items.collect::<Option<_>>().map(Self::List);
                }
                let items = (0..count).map(|_| Some((text(bytes)?, Self::read(bytes, deeper)?)));
                return items.collect::<Option<_>>().map(Self::Table);
            }
            _ => return None,
        })
    }
}

pub fn datum_to_script(lua: &Lua, host: &Host, datum: &Datum) -> Result<Script> {
    Ok(match datum {
        Datum::Bool(value) => Script::Boolean(*value),
        Datum::Number(value) => Script::Number(*value),
        Datum::Text(text) => Script::String(lua.create_string(text)?),
        Datum::Vector(value) => Script::Vector(vector(*value)),
        Datum::Entity(entity) => host.handle(lua, *entity)?,
    })
}

pub fn state_from_script(table: &Table) -> Result<BTreeMap<String, Datum>> {
    let mut state = BTreeMap::new();
    for pair in table.pairs::<String, Script>() {
        let (name, value) = pair?;
        let datum = match Note::from_script(&value)? {
            Note::Bool(value) => Datum::Bool(value),
            Note::Number(value) if value.is_finite() => Datum::Number(value),
            Note::Text(text) => Datum::Text(text),
            Note::Vector(value) if value.is_finite() => Datum::Vector(value),
            Note::Entity(bits) => Datum::Entity(Entity::from_bits(bits)),
            _ => {
                return Err(Error::runtime(format!(
                    "state.{name} has to be true, false, a number, text, a vector or an entity"
                )));
            }
        };
        state.insert(name, datum);
    }
    Ok(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_survive_the_way_to_others() {
        let inner = [
            ("a".to_owned(), Note::Nil),
            ("ü".to_owned(), Note::Bool(true)),
        ];
        let note = Note::List(vec![
            Note::Number(-0.1),
            Note::Text("häh".into()),
            Note::Vector(Vec3::new(1.0, 2.0, 3.0)),
            Note::Entity(1 << 40 | 7),
            Note::Table(inner.into()),
            Note::List(vec![]),
        ]);
        let bytes = note.encode();
        assert_eq!(Note::decode(&bytes), Some(note.clone()));
        for end in 0..bytes.len() {
            assert_eq!(Note::decode(&bytes[..end]), None);
        }
        let text = ron::to_string(&note).unwrap();
        assert_eq!(ron::from_str::<Note>(&text).unwrap(), note);
    }

    #[test]
    fn hostile_notes_are_refused() {
        let mut deep = [6, 1, 0, 0, 0].repeat(3000);
        deep.push(0);
        assert_eq!(Note::decode(&deep), None);
        let huge = [6, 255, 255, 255, 255, 0];
        assert_eq!(Note::decode(&huge), None);
        assert_eq!(Note::decode(&[3, 2, 0, 0, 0, 255, 254]), None);
        assert_eq!(Note::decode(&[9]), None);
    }
}
