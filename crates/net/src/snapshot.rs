use std::collections::{HashMap, HashSet};

use anyhow::{Context, Result, bail, ensure};
use narcoleptic_ecs::{ComponentInfo, Entity, Field, Shape, ShapedSeed, ShapedValue, Value, World};
use serde::{Deserialize, Serialize, de::DeserializeSeed};

const GONE: u8 = 255;

pub fn put(out: &mut Vec<u8>, value: &impl Serialize) {
    let bytes = std::mem::take(out);
    *out = postcard::to_extend(value, bytes).expect("plain data can always be written");
}

pub struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    pub fn take<T: Deserialize<'a>>(&mut self) -> Result<T> {
        let (value, rest) = postcard::take_from_bytes(self.0)?;
        self.0 = rest;
        Ok(value)
    }

    fn value(&mut self, shape: &'static Shape) -> Result<Value> {
        let mut deserializer = postcard::Deserializer::from_bytes(self.0);
        let value = ShapedSeed(shape).deserialize(&mut deserializer)?;
        self.0 = deserializer.finalize()?;
        Ok(value)
    }
}

pub fn write_gone(out: &mut Vec<u8>, entity: Entity) {
    put(out, &entity.to_bits());
    out.push(GONE);
}

pub fn write_start(out: &mut Vec<u8>, entity: Entity, components: usize) {
    put(out, &entity.to_bits());
    out.push(components as u8);
}

pub fn write_component<'a>(
    out: &mut Vec<u8>,
    component: u8,
    present: bool,
    fields: impl Iterator<Item = (usize, &'a [u8])> + Clone,
) {
    out.push(component);
    let mut mask = u64::from(present);
    for (i, _) in fields.clone() {
        mask |= 2 << i;
    }
    put(out, &mask);
    for (_, bytes) in fields {
        out.extend(bytes);
    }
}

pub fn fields(shape: &'static Shape) -> Option<&'static [Field]> {
    match shape {
        Shape::Struct { fields, .. } => {
            assert!(fields.len() < 63, "too many fields to replicate");
            Some(fields)
        }
        _ => None,
    }
}

pub fn mentions_entities(shape: &Shape) -> bool {
    match shape {
        Shape::Entity => true,
        Shape::Option(inner) | Shape::List(inner) | Shape::Map(inner) => mentions_entities(inner),
        Shape::Struct { fields, .. } => fields.iter().any(|field| mentions_entities(field.shape)),
        Shape::Enum { variants, .. } => variants
            .iter()
            .any(|variant| variant.payload.is_some_and(mentions_entities)),
        _ => false,
    }
}

pub fn encode(
    value: &Value,
    shape: &'static Shape,
    scratch: &mut Vec<u8>,
    mut each: impl FnMut(usize, &[u8]),
) {
    let mut write = |i: usize, value: &Value, shape| {
        let mut bytes = std::mem::take(scratch);
        bytes.clear();
        *scratch = postcard::to_extend(&ShapedValue(value, shape), bytes)
            .expect("values fit their own shape");
        each(i, scratch);
    };
    match (value, fields(shape)) {
        (Value::Struct(values), Some(fields)) => {
            for (i, ((_, value), field)) in values.iter().zip(fields).enumerate() {
                write(i, value, field.shape);
            }
        }
        (value, _) => write(0, value, shape),
    }
}

#[derive(Debug, Clone)]
pub struct Update {
    pub entity: u64,
    pub change: Change,
}

#[derive(Debug, Clone)]
pub enum Change {
    Gone,
    Components(Vec<(u8, Option<Value>)>),
}

pub fn read_update(reader: &mut Reader, components: &[ComponentInfo]) -> Result<Update> {
    let entity = reader.take()?;
    let count: u8 = reader.take()?;
    if count == GONE {
        return Ok(Update {
            entity,
            change: Change::Gone,
        });
    }
    let mut changes = Vec::new();
    for _ in 0..count {
        let component: u8 = reader.take()?;
        let info = components
            .get(usize::from(component))
            .context("unknown component")?;
        let mask: u64 = reader.take()?;
        if mask & 1 == 0 {
            changes.push((component, None));
            continue;
        }
        let value = match fields(info.shape) {
            Some(fields) => {
                ensure!(mask >> (fields.len() + 1) == 0, "unknown field");
                let mut values = Vec::new();
                for (i, field) in fields.iter().enumerate() {
                    if mask & 2 << i != 0 {
                        values.push((field.name, reader.value(field.shape)?));
                    }
                }
                Value::Struct(values)
            }
            None if mask == 3 => reader.value(info.shape)?,
            None => bail!("missing value"),
        };
        changes.push((component, Some(value)));
    }
    Ok(Update {
        entity,
        change: Change::Components(changes),
    })
}

#[derive(Default)]
pub struct Links {
    known: HashMap<u64, Entity>,
    back: HashMap<Entity, u64>,
    gone: HashSet<u64>,
}

impl Links {
    pub fn get(&self, remote: u64) -> Option<Entity> {
        self.known.get(&remote).copied()
    }

    pub fn remote(&self, local: Entity) -> Option<u64> {
        self.back.get(&local).copied()
    }

    pub fn get_or_spawn(&mut self, world: &mut World, remote: u64) -> Entity {
        if remote == Entity::NONE.to_bits() || self.gone.contains(&remote) {
            return Entity::NONE;
        }
        let back = &mut self.back;
        *self.known.entry(remote).or_insert_with(|| {
            let entity = world.spawn(());
            back.insert(entity, remote);
            entity
        })
    }

    pub fn despawn(&mut self, world: &mut World, remote: u64) {
        self.gone.insert(remote);
        if let Some(entity) = self.known.remove(&remote) {
            self.back.remove(&entity);
            world.despawn(entity);
        }
    }

    pub fn apply(
        &mut self,
        world: &mut World,
        entity: u64,
        info: &ComponentInfo,
        value: Option<Value>,
    ) -> Result<()> {
        let entity = self.get_or_spawn(world, entity);
        let Some(mut value) = value else {
            info.remove(world, entity);
            return Ok(());
        };
        value.map_entities(&mut |remote| self.get_or_spawn(world, remote.to_bits()));
        if info.has(world, entity) {
            info.patch(world, entity, value)?;
        } else {
            info.insert(world, entity, value)?;
        }
        Ok(())
    }
}
