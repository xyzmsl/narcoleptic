use std::{collections::BTreeMap, fmt};

use glam::{Quat, Vec2, Vec3, Vec4};
use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{DeserializeSeed, EnumAccess, Error as _, MapAccess, SeqAccess, VariantAccess, Visitor},
    ser::{Error as _, SerializeMap, SerializeSeq, SerializeStruct},
};

use crate::{Entity, Shape, Value};

pub struct ShapedValue<'a>(pub &'a Value, pub &'static Shape);

impl Serialize for ShapedValue<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match (self.0, self.1) {
            (Value::Bool(value), Shape::Bool) => s.serialize_bool(*value),
            (Value::Int(value), Shape::Int { .. }) => s.serialize_i64(*value),
            (Value::Float(value), Shape::F32) => s.serialize_f32(*value as f32),
            (Value::Float(value), Shape::F64) => s.serialize_f64(*value),
            (Value::String(value), Shape::String) => s.serialize_str(value),
            (Value::Vec2(value), Shape::Vec2) => value.to_array().serialize(s),
            (Value::Vec3(value), Shape::Vec3) => value.to_array().serialize(s),
            (Value::Vec4(value), Shape::Vec4) => value.to_array().serialize(s),
            (Value::Quat(value), Shape::Quat) => value.to_array().serialize(s),
            (Value::Entity(value), Shape::Entity) => s.serialize_u64(value.to_bits()),
            (Value::Option(None), Shape::Option(_)) => s.serialize_none(),
            (Value::Option(Some(inner)), Shape::Option(shape)) => {
                s.serialize_some(&ShapedValue(inner, shape))
            }
            (Value::List(items), Shape::List(shape)) => {
                let mut list = s.serialize_seq(Some(items.len()))?;
                for item in items {
                    list.serialize_element(&ShapedValue(item, shape))?;
                }
                list.end()
            }
            (Value::Map(items), Shape::Map(shape)) => {
                let mut map = s.serialize_map(Some(items.len()))?;
                for (name, item) in items {
                    map.serialize_entry(name, &ShapedValue(item, shape))?;
                }
                map.end()
            }
            (Value::Struct(values), Shape::Struct { name, fields, .. })
                if values.len() == fields.len() =>
            {
                let mut output = s.serialize_struct(name, fields.len())?;
                for ((_, value), field) in values.iter().zip(*fields) {
                    output.serialize_field(field.name, &ShapedValue(value, field.shape))?;
                }
                output.end()
            }
            (Value::Enum(chosen, payload), Shape::Enum { name, variants, .. }) => {
                let (index, variant) = (0..)
                    .zip(*variants)
                    .find(|(_, variant)| variant.name == *chosen)
                    .ok_or_else(|| S::Error::custom(format!("{name} has no {chosen}")))?;
                match (payload, variant.payload) {
                    (Some(value), Some(shape)) => s.serialize_newtype_variant(
                        name,
                        index,
                        variant.name,
                        &ShapedValue(value, shape),
                    ),
                    _ => s.serialize_unit_variant(name, index, variant.name),
                }
            }
            (value, shape) => Err(S::Error::custom(format!("{value:?} is not {shape:?}"))),
        }
    }
}

pub struct ShapedChanges<'a> {
    pub value: &'a Value,
    pub default: &'a Value,
    pub shape: &'static Shape,
}

impl Serialize for ShapedChanges<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match (self.value, self.default, self.shape) {
            (
                Value::Struct(values),
                Value::Struct(defaults),
                Shape::Struct { name, fields, .. },
            ) if values.len() == fields.len() && defaults.len() == fields.len() => {
                let changed: Vec<_> = values
                    .iter()
                    .zip(defaults)
                    .zip(*fields)
                    .filter(|((value, default), _)| value.1 != default.1)
                    .collect();
                let mut output = s.serialize_struct(name, changed.len())?;
                for (((_, value), _), field) in changed {
                    output.serialize_field(field.name, &ShapedValue(value, field.shape))?;
                }
                output.end()
            }
            _ => ShapedValue(self.value, self.shape).serialize(s),
        }
    }
}

#[derive(Clone, Copy)]
pub struct ShapedSeed(pub &'static Shape);

impl<'de> DeserializeSeed<'de> for ShapedSeed {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Value, D::Error> {
        Ok(match self.0 {
            Shape::Bool => Value::Bool(Deserialize::deserialize(d)?),
            Shape::Int { .. } => Value::Int(Deserialize::deserialize(d)?),
            Shape::F32 => Value::Float(f64::from(f32::deserialize(d)?)),
            Shape::F64 => Value::Float(Deserialize::deserialize(d)?),
            Shape::String => Value::String(Deserialize::deserialize(d)?),
            Shape::Vec2 => Value::Vec2(Vec2::from_array(Deserialize::deserialize(d)?)),
            Shape::Vec3 => Value::Vec3(Vec3::from_array(Deserialize::deserialize(d)?)),
            Shape::Vec4 => Value::Vec4(Vec4::from_array(Deserialize::deserialize(d)?)),
            Shape::Quat => Value::Quat(Quat::from_array(Deserialize::deserialize(d)?)),
            Shape::Entity => Value::Entity(Entity::from_bits(Deserialize::deserialize(d)?)),
            Shape::Option(_) => d.deserialize_option(self)?,
            Shape::List(_) => d.deserialize_seq(self)?,
            Shape::Map(_) => d.deserialize_map(self)?,
            Shape::Struct { name, names, .. } => d.deserialize_struct(name, names, self)?,
            Shape::Enum { name, names, .. } => d.deserialize_enum(name, names, self)?,
        })
    }
}

impl<'de> Visitor<'de> for ShapedSeed {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.0 {
            Shape::Option(_) => f.write_str("an optional value"),
            Shape::List(_) => f.write_str("a list"),
            Shape::Map(_) => f.write_str("named values"),
            Shape::Struct { name, .. } | Shape::Enum { name, .. } => f.write_str(name),
            other => write!(f, "{other:?}"),
        }
    }

    fn visit_none<E>(self) -> Result<Value, E> {
        Ok(Value::Option(None))
    }

    fn visit_some<D: Deserializer<'de>>(self, d: D) -> Result<Value, D::Error> {
        let Shape::Option(inner) = self.0 else {
            return Err(D::Error::custom("unexpected optional value"));
        };
        let value = ShapedSeed(inner).deserialize(d)?;
        Ok(Value::Option(Some(Box::new(value))))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        match self.0 {
            Shape::List(shape) => {
                let mut items = Vec::new();
                while let Some(item) = seq.next_element_seed(ShapedSeed(shape))? {
                    items.push(item);
                }
                Ok(Value::List(items))
            }
            Shape::Struct { fields, .. } => {
                let mut values = Vec::with_capacity(fields.len());
                for (i, field) in fields.iter().enumerate() {
                    let value = seq
                        .next_element_seed(ShapedSeed(field.shape))?
                        .ok_or_else(|| A::Error::invalid_length(i, &self))?;
                    values.push((field.name, value));
                }
                Ok(Value::Struct(values))
            }
            _ => Err(A::Error::custom("unexpected list")),
        }
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        if let Shape::Map(shape) = self.0 {
            let mut items = BTreeMap::new();
            while let Some(name) = map.next_key::<String>()? {
                let item = map.next_value_seed(ShapedSeed(shape))?;
                if let Some(twice) = items.insert(name.clone(), item) {
                    return Err(A::Error::custom(format!(
                        "{name} is there twice: {twice:?}"
                    )));
                }
            }
            return Ok(Value::Map(items));
        }
        let Shape::Struct { fields, names, .. } = self.0 else {
            return Err(A::Error::custom("unexpected fields"));
        };
        let mut values: Vec<(&'static str, Value)> = Vec::with_capacity(fields.len());
        while let Some(i) = map.next_key_seed(NameSeed(names))? {
            let field = &fields[i];
            if values.iter().any(|(name, _)| *name == field.name) {
                return Err(A::Error::duplicate_field(field.name));
            }
            values.push((field.name, map.next_value_seed(ShapedSeed(field.shape))?));
        }
        Ok(Value::Struct(values))
    }

    fn visit_enum<A: EnumAccess<'de>>(self, data: A) -> Result<Value, A::Error> {
        let Shape::Enum {
            variants, names, ..
        } = self.0
        else {
            return Err(A::Error::custom("unexpected enum"));
        };
        let (i, access) = data.variant_seed(NameSeed(names))?;
        let payload = match variants[i].payload {
            Some(shape) => Some(Box::new(access.newtype_variant_seed(ShapedSeed(shape))?)),
            None => {
                access.unit_variant()?;
                None
            }
        };
        Ok(Value::Enum(variants[i].name, payload))
    }
}

struct NameSeed(&'static [&'static str]);

impl<'de> DeserializeSeed<'de> for NameSeed {
    type Value = usize;

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<usize, D::Error> {
        d.deserialize_identifier(self)
    }
}

impl Visitor<'_> for NameSeed {
    type Value = usize;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "one of {}", self.0.join(", "))
    }

    fn visit_str<E: serde::de::Error>(self, name: &str) -> Result<usize, E> {
        self.0
            .iter()
            .position(|known| *known == name)
            .ok_or_else(|| {
                E::custom(format!(
                    "unknown name `{name}`, expected {}",
                    self.0.join(", ")
                ))
            })
    }

    fn visit_u64<E: serde::de::Error>(self, index: u64) -> Result<usize, E> {
        usize::try_from(index)
            .ok()
            .filter(|&i| i < self.0.len())
            .ok_or_else(|| E::custom(format!("unknown variant number {index}")))
    }
}
