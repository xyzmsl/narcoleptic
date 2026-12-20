use glam::{Quat, Vec2, Vec3, Vec4};
use mlua::{Error, Lua, Result, Table, Value as Script, Vector};
use narcoleptic_ecs::{Entity, Shape, Value, Variant};

use crate::{
    api::{ComponentRef, Handle, Rotation},
    host::Host,
};

pub fn vector(value: Vec3) -> Vector {
    Vector::new(value.x, value.y, value.z)
}

pub fn from_vector(value: Vector) -> Vec3 {
    Vec3::new(value.x(), value.y(), value.z())
}

fn mismatch<T>(wanted: &str, found: &Script) -> Result<T> {
    let found = match found {
        Script::Integer(_) => "number",
        other => other.type_name(),
    };
    Err(Error::runtime(format!("expected {wanted}, found {found}")))
}

fn inside<T>(name: &str, result: Result<T>) -> Result<T> {
    result.map_err(|error| match error {
        Error::RuntimeError(message) => Error::runtime(format!("{name}: {message}")),
        other => other,
    })
}

pub fn is_plain(variants: &[Variant]) -> bool {
    variants.iter().all(|variant| {
        matches!(
            variant.payload,
            Some(Shape::Bool | Shape::F64 | Shape::String | Shape::Vec3 | Shape::Entity)
        )
    })
}

pub fn to_script(lua: &Lua, host: &Host, value: &Value, shape: &'static Shape) -> Result<Script> {
    let list = |numbers: &[f32]| -> Result<Script> {
        let table = lua.create_sequence_from(numbers.iter().copied())?;
        table.set_readonly(true);
        Ok(Script::Table(table))
    };
    Ok(match (value, shape) {
        (Value::Bool(value), _) => Script::Boolean(*value),
        (Value::Int(value), _) => Script::Number(*value as f64),
        (Value::Float(value), _) => Script::Number(*value),
        (Value::String(value), _) => Script::String(lua.create_string(value)?),
        (Value::Vec2(value), _) => list(&value.to_array())?,
        (Value::Vec3(value), _) => Script::Vector(vector(*value)),
        (Value::Vec4(value), _) => list(&value.to_array())?,
        (Value::Quat(value), _) => Script::UserData(lua.create_userdata(Rotation(*value))?),
        (Value::Entity(value), _) => host.handle(lua, *value)?,
        (Value::Option(None), _) => Script::Nil,
        (Value::Option(Some(value)), Shape::Option(shape)) => to_script(lua, host, value, shape)?,
        (Value::List(items), Shape::List(shape)) => {
            let table = lua.create_table_with_capacity(items.len(), 0)?;
            for item in items {
                table.raw_push(to_script(lua, host, item, shape)?)?;
            }
            table.set_readonly(true);
            Script::Table(table)
        }
        (Value::Map(items), Shape::Map(shape)) => {
            let table = lua.create_table_with_capacity(0, items.len())?;
            for (name, item) in items {
                table.raw_set(name.as_str(), to_script(lua, host, item, shape)?)?;
            }
            table.set_readonly(true);
            Script::Table(table)
        }
        (Value::Struct(values), Shape::Struct { fields, .. }) => {
            let table = lua.create_table_with_capacity(0, values.len())?;
            for ((name, value), field) in values.iter().zip(*fields) {
                table.raw_set(*name, to_script(lua, host, value, field.shape)?)?;
            }
            table.set_readonly(true);
            Script::Table(table)
        }
        (Value::Enum(name, payload), Shape::Enum { variants, .. }) => {
            let shape = variants
                .iter()
                .find(|variant| variant.name == *name)
                .and_then(|variant| variant.payload);
            let (Some(payload), Some(shape)) = (payload, shape) else {
                return Ok(Script::String(lua.create_string(name)?));
            };
            let payload = to_script(lua, host, payload, shape)?;
            if is_plain(variants) {
                return Ok(payload);
            }
            let table = lua.create_table()?;
            table.raw_set(*name, payload)?;
            table.set_readonly(true);
            Script::Table(table)
        }
        (value, _) => return Err(Error::runtime(format!("{value:?} can't be read"))),
    })
}

pub fn from_script(value: &Script, shape: &'static Shape) -> Result<Value> {
    Ok(match shape {
        Shape::Bool => match value {
            Script::Boolean(value) => Value::Bool(*value),
            other => return mismatch("true or false", other),
        },
        Shape::Int { min, max } => {
            let number = number(value)?;
            if number.fract() != 0.0 || number < *min as f64 || number > *max as f64 {
                return Err(Error::runtime(format!(
                    "{number} is not a whole number from {min} to {max}"
                )));
            }
            Value::Int(number as i64)
        }
        Shape::F32 => {
            let number = number(value)?;
            finite(number as f32)?;
            Value::Float(number)
        }
        Shape::F64 => Value::Float(number(value)?),
        Shape::String => match value {
            Script::String(text) => Value::String(text.to_str()?.to_owned()),
            other => return mismatch("text", other),
        },
        Shape::Vec2 => Value::Vec2(Vec2::from_array(numbers(value)?)),
        Shape::Vec4 => Value::Vec4(Vec4::from_array(numbers(value)?)),
        Shape::Vec3 => match value {
            Script::Vector(value) => {
                let value = from_vector(*value);
                for number in value.to_array() {
                    finite(number)?;
                }
                Value::Vec3(value)
            }
            other => return mismatch("a vector", other),
        },
        Shape::Quat => match value {
            Script::UserData(data) if data.is::<Rotation>() => {
                Value::Quat(rotation(data.borrow::<Rotation>()?.0)?)
            }
            other => return mismatch("a rotation", other),
        },
        Shape::Entity => Value::Entity(match value {
            Script::Nil => Entity::NONE,
            Script::UserData(data) if data.is::<Handle>() => data.borrow::<Handle>()?.0,
            other => return mismatch("an entity", other),
        }),
        Shape::Option(shape) => Value::Option(match value {
            Script::Nil => None,
            value => Some(Box::new(from_script(value, shape)?)),
        }),
        Shape::List(shape) => {
            let mut items = Vec::new();
            for (i, item) in table("a list", value)?
                .sequence_values::<Script>()
                .enumerate()
            {
                items.push(inside(&(i + 1).to_string(), from_script(&item?, shape))?);
            }
            Value::List(items)
        }
        Shape::Map(shape) => {
            let items = table("a table", value)?.pairs::<String, Script>();
            Value::Map(
                items
                    .map(|item| {
                        let (name, item) = item?;
                        let item = inside(&name, from_script(&item, shape))?;
                        Ok((name, item))
                    })
                    .collect::<Result<_>>()?,
            )
        }
        Shape::Struct { fields, names, .. } => {
            let mut values = Vec::new();
            for pair in table("a table", value)?.pairs::<String, Script>() {
                let (name, value) = pair?;
                let field = fields.iter().find(|field| field.name == name);
                let field = field.ok_or_else(|| unknown(&name, names))?;
                values.push((field.name, inside(&name, from_script(&value, field.shape))?));
            }
            values.sort_by_key(|(name, _)| *name);
            Value::Struct(values)
        }
        Shape::Enum {
            variants, names, ..
        } => {
            if is_plain(variants) {
                return plain(value, variants);
            }
            let (name, payload) = match value {
                Script::String(name) => (name.to_str()?.to_owned(), None),
                Script::Table(table) => {
                    let mut pairs = table.pairs::<String, Script>();
                    match (pairs.next().transpose()?, pairs.next()) {
                        (Some((name, payload)), None) => (name, Some(payload)),
                        _ => {
                            return Err(Error::runtime(format!(
                                "expected exactly one of {}",
                                names.join(", ")
                            )));
                        }
                    }
                }
                other => return mismatch(&format!("one of {}", names.join(", ")), other),
            };
            let variant = variants.iter().find(|variant| variant.name == name);
            let variant = variant.ok_or_else(|| unknown(&name, names))?;
            let payload = match (payload, variant.payload) {
                (Some(payload), Some(shape)) => {
                    Some(Box::new(inside(&name, from_script(&payload, shape))?))
                }
                (None, None) => None,
                (None, Some(_)) => {
                    return Err(Error::runtime(format!("{name} needs a value")));
                }
                (Some(_), None) => {
                    return Err(Error::runtime(format!("{name} doesn't have a value")));
                }
            };
            Value::Enum(variant.name, payload)
        }
    })
}

pub fn component(value: &Script, host: &Host, shape: &'static Shape) -> Result<Value> {
    if let Script::UserData(data) = value
        && let Ok(other) = data.borrow::<ComponentRef>()
        && std::ptr::eq(other.info.shape, shape)
    {
        return other.read(host);
    }
    from_script(value, shape)
}

pub fn rotation(value: Quat) -> Result<Quat> {
    if value.is_finite() && value.length_squared() > 1e-12 {
        Ok(value.normalize())
    } else {
        Err(Error::runtime("this is not a valid rotation"))
    }
}

pub fn unknown(name: &str, known: &[&str]) -> Error {
    Error::runtime(format!(
        "there is no {name} here, only {}",
        known.join(", ")
    ))
}

fn plain(value: &Script, variants: &'static [Variant]) -> Result<Value> {
    for variant in variants {
        let Some(shape) = variant.payload else {
            continue;
        };
        let fits = match (shape, value) {
            (Shape::Bool, Script::Boolean(_))
            | (Shape::F64, Script::Number(_) | Script::Integer(_))
            | (Shape::String, Script::String(_))
            | (Shape::Vec3, Script::Vector(_)) => true,
            (Shape::Entity, Script::UserData(data)) => data.is::<Handle>(),
            _ => false,
        };
        if fits {
            let payload = Some(Box::new(from_script(value, shape)?));
            return Ok(Value::Enum(variant.name, payload));
        }
    }
    mismatch("true, false, a number, text, a vector or an entity", value)
}

fn table<'a>(wanted: &str, value: &'a Script) -> Result<&'a Table> {
    match value {
        Script::Table(table) => Ok(table),
        other => mismatch(wanted, other),
    }
}

fn finite(number: f32) -> Result<()> {
    if number.is_finite() {
        Ok(())
    } else {
        Err(Error::runtime(format!("{number} is not a usable number")))
    }
}

fn number(value: &Script) -> Result<f64> {
    let number = match value {
        Script::Number(number) => *number,
        Script::Integer(number) => *number as f64,
        other => return mismatch("a number", other),
    };
    if number.is_finite() {
        Ok(number)
    } else {
        Err(Error::runtime(format!("{number} is not a usable number")))
    }
}

fn numbers<const N: usize>(value: &Script) -> Result<[f32; N]> {
    let table = table("a list of numbers", value)?;
    let mut result = [0.0; N];
    for (i, slot) in result.iter_mut().enumerate() {
        *slot = number(&table.raw_get(i + 1)?)? as f32;
        finite(*slot)?;
    }
    Ok(result)
}
