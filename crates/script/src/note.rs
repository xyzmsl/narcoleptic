use std::collections::BTreeMap;

use glam::Vec3;
use narcoleptic_ecs::Entity;
use serde::{Deserialize, Serialize};

const DEEPEST: usize = 16;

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

    pub fn is_too_deep(&self) -> bool {
        self.depth() > DEEPEST
    }

    fn depth(&self) -> usize {
        match self {
            Self::List(items) => 1 + items.iter().map(Self::depth).max().unwrap_or(0),
            Self::Table(items) => 1 + items.values().map(Self::depth).max().unwrap_or(0),
            _ => 0,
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
