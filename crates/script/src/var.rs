use std::collections::BTreeMap;

use glam::{Quat, Vec2, Vec3, Vec4};
use narcoleptic_ecs::{Entity, Shape, Value, Variant};
use narcoleptic_scene::Datum;

use crate::{
    note::Note,
    problem::{Problem, Result, problem, unknown},
};

pub const DEEPEST: usize = 60;
pub const MOST_ITEMS: usize = 50_000;

#[derive(Debug, Clone, PartialEq)]
pub enum Call {
    Luau(mlua::Function),
    Other(u32),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub enum Var {
    #[default]
    Nil,
    Bool(bool),
    Number(f64),
    Text(String),
    Vector(Vec3),
    Rotation(Quat),
    Entity(Entity),
    Function(Call),
    List(Vec<Var>),
    Table(BTreeMap<String, Var>),
}

impl From<bool> for Var {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<f64> for Var {
    fn from(value: f64) -> Self {
        Self::Number(value)
    }
}

impl From<f32> for Var {
    fn from(value: f32) -> Self {
        Self::Number(value.into())
    }
}

impl From<Vec3> for Var {
    fn from(value: Vec3) -> Self {
        Self::Vector(value)
    }
}

impl From<Quat> for Var {
    fn from(value: Quat) -> Self {
        Self::Rotation(value)
    }
}

impl From<String> for Var {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<Entity> for Var {
    fn from(value: Entity) -> Self {
        if value == Entity::NONE {
            Self::Nil
        } else {
            Self::Entity(value)
        }
    }
}

impl From<()> for Var {
    fn from((): ()) -> Self {
        Self::Nil
    }
}

impl From<&[Entity]> for Var {
    fn from(entities: &[Entity]) -> Self {
        Self::List(entities.iter().map(|&entity| entity.into()).collect())
    }
}

impl<T: Into<Self>> From<Option<T>> for Var {
    fn from(value: Option<T>) -> Self {
        value.map_or(Self::Nil, Into::into)
    }
}

impl From<&Datum> for Var {
    fn from(datum: &Datum) -> Self {
        match datum {
            Datum::Bool(value) => Self::Bool(*value),
            Datum::Number(value) => Self::Number(*value),
            Datum::Text(text) => Self::Text(text.clone()),
            Datum::Vector(value) => Self::Vector(*value),
            Datum::Entity(entity) => (*entity).into(),
        }
    }
}

impl Var {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Nil => "nothing",
            Self::Bool(_) => "true or false",
            Self::Number(_) => "number",
            Self::Text(_) => "text",
            Self::Vector(_) => "vector",
            Self::Rotation(_) => "rotation",
            Self::Entity(_) => "entity",
            Self::Function(_) => "function",
            Self::List(_) => "list",
            Self::Table(_) => "table",
        }
    }

    pub fn mismatch(&self, wanted: &str) -> Problem {
        problem(format!("expected {wanted}, found {}", self.kind()))
    }

    pub fn number(&self) -> Result<f64> {
        match self {
            Self::Number(number) if number.is_finite() => Ok(*number),
            Self::Number(number) => Err(problem(format!("{number} is not a usable number"))),
            other => Err(other.mismatch("a number")),
        }
    }

    pub fn text(&self) -> Result<&str> {
        match self {
            Self::Text(text) => Ok(text),
            other => Err(other.mismatch("text")),
        }
    }

    pub fn list(&self) -> Result<&[Self]> {
        match self {
            Self::List(items) => Ok(items),
            Self::Table(items) if items.is_empty() => Ok(&[]),
            other => Err(other.mismatch("a list")),
        }
    }

    pub fn table(&self) -> Result<impl Iterator<Item = (&String, &Self)>> {
        match self {
            Self::Table(items) => Ok(Some(items).into_iter().flatten()),
            Self::List(items) if items.is_empty() => Ok(None.into_iter().flatten()),
            other => Err(other.mismatch("a table")),
        }
    }

    pub fn from_value(value: &Value, shape: &'static Shape) -> Result<Self> {
        let numbers =
            |numbers: &[f32]| Self::List(numbers.iter().map(|&number| number.into()).collect());
        Ok(match (value, shape) {
            (Value::Bool(value), _) => Self::Bool(*value),
            (Value::Int(value), _) => Self::Number(*value as f64),
            (Value::Float(value), _) => Self::Number(*value),
            (Value::String(value), _) => Self::Text(value.clone()),
            (Value::Vec2(value), _) => numbers(&value.to_array()),
            (Value::Vec3(value), _) => Self::Vector(*value),
            (Value::Vec4(value), _) => numbers(&value.to_array()),
            (Value::Quat(value), _) => Self::Rotation(*value),
            (Value::Entity(value), _) => (*value).into(),
            (Value::Option(None), _) => Self::Nil,
            (Value::Option(Some(value)), Shape::Option(shape)) => Self::from_value(value, shape)?,
            (Value::List(items), Shape::List(shape)) => Self::List(
                items
                    .iter()
                    .map(|item| Self::from_value(item, shape))
                    .collect::<Result<_>>()?,
            ),
            (Value::Map(items), Shape::Map(shape)) => Self::Table(
                items
                    .iter()
                    .map(|(name, item)| Ok((name.clone(), Self::from_value(item, shape)?)))
                    .collect::<Result<_>>()?,
            ),
            (Value::Struct(values), Shape::Struct { fields, .. }) => Self::Table(
                values
                    .iter()
                    .zip(*fields)
                    .map(|((name, value), field)| {
                        Ok(((*name).to_owned(), Self::from_value(value, field.shape)?))
                    })
                    .collect::<Result<_>>()?,
            ),
            (Value::Enum(name, payload), Shape::Enum { variants, .. }) => {
                let shape = variants
                    .iter()
                    .find(|variant| variant.name == *name)
                    .and_then(|variant| variant.payload);
                let (Some(payload), Some(shape)) = (payload, shape) else {
                    return Ok(Self::Text((*name).to_owned()));
                };
                let payload = Self::from_value(payload, shape)?;
                if is_plain(variants) {
                    return Ok(payload);
                }
                Self::Table([((*name).to_owned(), payload)].into())
            }
            (value, _) => return Err(problem(format!("{value:?} can't be read"))),
        })
    }

    pub fn to_value(&self, shape: &'static Shape) -> Result<Value> {
        Ok(match shape {
            Shape::Bool => match self {
                Self::Bool(value) => Value::Bool(*value),
                other => return Err(other.mismatch("true or false")),
            },
            Shape::Int { min, max } => {
                let number = self.number()?;
                if number.fract() != 0.0 || number < *min as f64 || number > *max as f64 {
                    return Err(problem(format!(
                        "{number} is not a whole number from {min} to {max}"
                    )));
                }
                Value::Int(number as i64)
            }
            Shape::F32 => {
                let number = self.number()?;
                finite(number as f32)?;
                Value::Float(number)
            }
            Shape::F64 => Value::Float(self.number()?),
            Shape::String => Value::String(self.text()?.to_owned()),
            Shape::Vec2 => Value::Vec2(Vec2::from_array(self.numbers()?)),
            Shape::Vec4 => Value::Vec4(Vec4::from_array(self.numbers()?)),
            Shape::Vec3 => match self {
                Self::Vector(value) => {
                    for number in value.to_array() {
                        finite(number)?;
                    }
                    Value::Vec3(*value)
                }
                other => return Err(other.mismatch("a vector")),
            },
            Shape::Quat => match self {
                Self::Rotation(value) => Value::Quat(rotation(*value)?),
                other => return Err(other.mismatch("a rotation")),
            },
            Shape::Entity => Value::Entity(match self {
                Self::Nil => Entity::NONE,
                Self::Entity(entity) => *entity,
                other => return Err(other.mismatch("an entity")),
            }),
            Shape::Option(shape) => Value::Option(match self {
                Self::Nil => None,
                value => Some(Box::new(value.to_value(shape)?)),
            }),
            Shape::List(shape) => Value::List(
                self.list()?
                    .iter()
                    .enumerate()
                    .map(|(i, item)| inside(&(i + 1).to_string(), item.to_value(shape)))
                    .collect::<Result<_>>()?,
            ),
            Shape::Map(shape) => Value::Map(
                self.table()?
                    .map(|(name, item)| Ok((name.clone(), inside(name, item.to_value(shape))?)))
                    .collect::<Result<_>>()?,
            ),
            Shape::Struct { fields, names, .. } => {
                let mut values = Vec::new();
                for (name, value) in self.table()? {
                    let field = fields.iter().find(|field| field.name == name);
                    let field = field.ok_or_else(|| unknown(name, names))?;
                    values.push((field.name, inside(name, value.to_value(field.shape))?));
                }
                Value::Struct(values)
            }
            Shape::Enum {
                variants, names, ..
            } => {
                if is_plain(variants) {
                    return self.plain(variants);
                }
                let (name, payload) = match self {
                    Self::Text(name) => (name, None),
                    Self::Table(items) if items.len() == 1 => {
                        let (name, payload) = items.iter().next().expect("there is one");
                        (name, Some(payload))
                    }
                    Self::Table(_) => {
                        return Err(problem(format!(
                            "expected exactly one of {}",
                            names.join(", ")
                        )));
                    }
                    other => {
                        return Err(other.mismatch(&format!("one of {}", names.join(", "))));
                    }
                };
                let variant = variants.iter().find(|variant| variant.name == name);
                let variant = variant.ok_or_else(|| unknown(name, names))?;
                let payload = match (payload, variant.payload) {
                    (Some(payload), Some(shape)) => {
                        Some(Box::new(inside(name, payload.to_value(shape))?))
                    }
                    (None, None) => None,
                    (None, Some(_)) => return Err(problem(format!("{name} needs a value"))),
                    (Some(_), None) => {
                        return Err(problem(format!("{name} doesn't have a value")));
                    }
                };
                Value::Enum(variant.name, payload)
            }
        })
    }

    fn plain(&self, variants: &'static [Variant]) -> Result<Value> {
        for variant in variants {
            let Some(shape) = variant.payload else {
                continue;
            };
            let fits = matches!(
                (shape, self),
                (Shape::Bool, Self::Bool(_))
                    | (Shape::F64, Self::Number(_))
                    | (Shape::String, Self::Text(_))
                    | (Shape::Vec3, Self::Vector(_))
                    | (Shape::Entity, Self::Entity(_))
            );
            if fits {
                let payload = Some(Box::new(self.to_value(shape)?));
                return Ok(Value::Enum(variant.name, payload));
            }
        }
        Err(self.mismatch("true, false, a number, text, a vector or an entity"))
    }

    fn numbers<const N: usize>(&self) -> Result<[f32; N]> {
        let list = self.list()?;
        if list.len() != N {
            return Err(problem(format!(
                "expected {N} numbers, found {}",
                list.len()
            )));
        }
        let mut result = [0.0; N];
        for (item, slot) in list.iter().zip(&mut result) {
            *slot = item.number()? as f32;
            finite(*slot)?;
        }
        Ok(result)
    }

    pub fn to_datum(&self, name: &str) -> Result<Datum> {
        Ok(match self {
            Self::Bool(value) => Datum::Bool(*value),
            Self::Number(value) if value.is_finite() => Datum::Number(*value),
            Self::Text(text) => Datum::Text(text.clone()),
            Self::Vector(value) if value.is_finite() => Datum::Vector(*value),
            Self::Entity(entity) => Datum::Entity(*entity),
            _ => {
                return Err(problem(format!(
                    "state.{name} has to be true, false, a number, text, a vector or an entity"
                )));
            }
        })
    }

    pub fn to_note(&self) -> Result<Note> {
        Ok(match self {
            Self::Nil => Note::Nil,
            Self::Bool(value) => Note::Bool(*value),
            Self::Number(value) => Note::Number(*value),
            Self::Text(text) => Note::Text(text.clone()),
            Self::Vector(value) => Note::Vector(*value),
            Self::Entity(entity) => Note::Entity(entity.to_bits()),
            Self::List(items) => {
                Note::List(items.iter().map(Self::to_note).collect::<Result<_>>()?)
            }
            Self::Table(items) => Note::Table(
                items
                    .iter()
                    .map(|(name, item)| Ok((name.clone(), item.to_note()?)))
                    .collect::<Result<_>>()?,
            ),
            other => {
                return Err(problem(format!(
                    "a {} can't be sent or saved",
                    other.kind()
                )));
            }
        })
    }

    pub fn var_of(note: &Note, is_there: &impl Fn(Entity) -> bool) -> Self {
        match note {
            Note::Nil => Self::Nil,
            Note::Bool(value) => Self::Bool(*value),
            Note::Number(value) => Self::Number(*value),
            Note::Text(text) => Self::Text(text.clone()),
            Note::Vector(value) => Self::Vector(*value),
            Note::Entity(bits) => {
                let entity = Entity::from_bits(*bits);
                if is_there(entity) {
                    entity.into()
                } else {
                    Self::Nil
                }
            }
            Note::List(items) => Self::List(
                items
                    .iter()
                    .map(|item| Self::var_of(item, is_there))
                    .collect(),
            ),
            Note::Table(items) => Self::Table(
                items
                    .iter()
                    .map(|(name, item)| (name.clone(), Self::var_of(item, is_there)))
                    .collect(),
            ),
        }
    }

    pub fn write(&self, out: &mut Vec<u8>) {
        fn text(out: &mut Vec<u8>, text: &str) {
            out.extend((text.len() as u32).to_le_bytes());
            out.extend(text.as_bytes());
        }
        match self {
            Self::Nil | Self::Function(Call::Luau(_)) => out.push(0),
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
                value
                    .to_array()
                    .iter()
                    .for_each(|part| out.extend(part.to_le_bytes()));
            }
            Self::Entity(entity) => {
                out.push(5);
                out.extend(entity.to_bits().to_le_bytes());
            }
            Self::List(items) => {
                out.push(6);
                out.extend((items.len() as u32).to_le_bytes());
                items.iter().for_each(|item| item.write(out));
            }
            Self::Table(items) => {
                out.push(7);
                out.extend((items.len() as u32).to_le_bytes());
                for (name, item) in items {
                    text(out, name);
                    item.write(out);
                }
            }
            Self::Rotation(value) => {
                out.push(8);
                value
                    .to_array()
                    .iter()
                    .for_each(|part| out.extend(part.to_le_bytes()));
            }
            Self::Function(Call::Other(id)) => {
                out.push(9);
                out.extend(id.to_le_bytes());
            }
        }
    }

    pub fn read(bytes: &mut &[u8], deeper: usize) -> Option<Self> {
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
            Some(String::from_utf8_lossy(text).into_owned())
        }
        fn numbers<const N: usize>(bytes: &mut &[u8]) -> Option<[f32; N]> {
            let mut numbers = [0.0; N];
            for number in &mut numbers {
                *number = f32::from_le_bytes(take(bytes)?);
            }
            Some(numbers)
        }
        let [kind] = take(bytes)?;
        Some(match kind {
            0 => Self::Nil,
            1 => Self::Bool(take::<1>(bytes)? != [0]),
            2 => Self::Number(f64::from_le_bytes(take(bytes)?)),
            3 => Self::Text(text(bytes)?),
            4 => Self::Vector(Vec3::from_array(numbers(bytes)?)),
            5 => Entity::from_bits(u64::from_le_bytes(take(bytes)?)).into(),
            6 => {
                let deeper = deeper.checked_sub(1)?;
                let count = length(bytes)?;
                let items = (0..count).map(|_| Self::read(bytes, deeper));
                Self::List(items.collect::<Option<_>>()?)
            }
            7 => {
                let deeper = deeper.checked_sub(1)?;
                let count = length(bytes)?;
                let items = (0..count).map(|_| Some((text(bytes)?, Self::read(bytes, deeper)?)));
                Self::Table(items.collect::<Option<_>>()?)
            }
            8 => Self::Rotation(Quat::from_array(numbers(bytes)?)),
            9 => Self::Function(Call::Other(u32::from_le_bytes(take(bytes)?))),
            _ => return None,
        })
    }
}

pub fn is_plain(variants: &[Variant]) -> bool {
    variants.iter().all(|variant| {
        matches!(
            variant.payload,
            Some(Shape::Bool | Shape::F64 | Shape::String | Shape::Vec3 | Shape::Entity)
        )
    })
}

pub fn rotation(value: Quat) -> Result<Quat> {
    if value.is_finite() && value.length_squared() > 1e-12 {
        Ok(value.normalize())
    } else {
        Err(problem("this is not a valid rotation"))
    }
}

fn inside<T>(name: &str, result: Result<T>) -> Result<T> {
    result.map_err(|error| problem(format!("{name}: {error}")))
}

fn finite(number: f32) -> Result<()> {
    if number.is_finite() {
        Ok(())
    } else {
        Err(problem(format!("{number} is not a usable number")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_survive_the_way_to_other_languages() {
        let inner = [
            ("ü".to_owned(), Var::Rotation(Quat::from_rotation_x(0.3))),
            ("f".to_owned(), Var::Function(Call::Other(7))),
        ];
        let var = Var::List(vec![
            Var::Nil,
            Var::Bool(true),
            Var::Number(-0.1),
            Var::Text("häh".into()),
            Var::Vector(Vec3::new(1.0, 2.0, 3.0)),
            Var::Entity(Entity::from_bits(1 << 40 | 7)),
            Var::Table(inner.into()),
            Var::List(vec![]),
        ]);
        let mut bytes = Vec::new();
        var.write(&mut bytes);
        assert_eq!(Var::read(&mut &bytes[..], DEEPEST), Some(var));
        for end in 0..bytes.len() {
            assert_eq!(Var::read(&mut &bytes[..end], DEEPEST), None);
        }
        let mut deep = [6, 1, 0, 0, 0].repeat(3000);
        deep.push(0);
        assert_eq!(Var::read(&mut &deep[..], DEEPEST), None);
        assert_eq!(
            Var::read(&mut &[6, 255, 255, 255, 255, 0][..], DEEPEST),
            None
        );
        assert_eq!(Var::read(&mut &[77][..], DEEPEST), None);
    }
}
