use std::{collections::BTreeMap, fmt};

use glam::{Quat, Vec2, Vec3, Vec4};

use crate::Entity;

#[derive(Debug)]
pub enum Shape {
    Bool,
    Int {
        min: i64,
        max: i64,
    },
    F32,
    F64,
    String,
    Vec2,
    Vec3,
    Vec4,
    Quat,
    Entity,
    Option(&'static Shape),
    List(&'static Shape),
    Map(&'static Shape),
    Struct {
        name: &'static str,
        fields: &'static [Field],
        names: &'static [&'static str],
    },
    Enum {
        name: &'static str,
        variants: &'static [Variant],
        names: &'static [&'static str],
    },
}

#[derive(Debug)]
pub struct Field {
    pub name: &'static str,
    pub doc: &'static str,
    pub shape: &'static Shape,
}

#[derive(Debug)]
pub struct Variant {
    pub name: &'static str,
    pub doc: &'static str,
    pub payload: Option<&'static Shape>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Float(f64),
    String(String),
    Vec2(Vec2),
    Vec3(Vec3),
    Vec4(Vec4),
    Quat(Quat),
    Entity(Entity),
    Option(Option<Box<Value>>),
    List(Vec<Value>),
    Map(BTreeMap<String, Value>),
    Struct(Vec<(&'static str, Value)>),
    Enum(&'static str, Option<Box<Value>>),
}

impl Value {
    pub fn map_entities(&mut self, f: &mut impl FnMut(Entity) -> Entity) {
        match self {
            Self::Entity(entity) => *entity = f(*entity),
            Self::Option(Some(inner)) | Self::Enum(_, Some(inner)) => inner.map_entities(f),
            Self::List(items) => items.iter_mut().for_each(|item| item.map_entities(f)),
            Self::Map(items) => items.values_mut().for_each(|item| item.map_entities(f)),
            Self::Struct(fields) => fields
                .iter_mut()
                .for_each(|(_, field)| field.map_entities(f)),
            _ => {}
        }
    }

    pub fn into_struct(self) -> Result<Vec<(&'static str, Value)>, ReflectError> {
        match self {
            Self::Struct(fields) => Ok(fields),
            other => Err(ReflectError::mismatch("a struct", &other)),
        }
    }

    pub fn into_enum(self) -> Result<(&'static str, Option<Box<Value>>), ReflectError> {
        match self {
            Self::Enum(variant, payload) => Ok((variant, payload)),
            other => Err(ReflectError::mismatch("an enum", &other)),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReflectError {
    path: Vec<String>,
    message: String,
}

impl ReflectError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            path: Vec::new(),
            message: message.into(),
        }
    }

    fn mismatch(expected: &str, found: &Value) -> Self {
        Self::new(format!("expected {expected}, found {found:?}"))
    }

    pub fn inside(mut self, name: impl Into<String>) -> Self {
        self.path.insert(0, name.into());
        self
    }
}

impl fmt::Display for ReflectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.path.is_empty() {
            write!(f, "{}: ", self.path.join("."))?;
        }
        f.write_str(&self.message)
    }
}

impl std::error::Error for ReflectError {}

pub trait Reflect: Default {
    const SHAPE: &'static Shape;

    fn to_value(&self) -> Value;

    fn apply(&mut self, value: Value) -> Result<(), ReflectError>;

    fn from_value(value: Value) -> Result<Self, ReflectError> {
        let mut result = Self::default();
        result.apply(value)?;
        Ok(result)
    }
}

macro_rules! plain {
    ($($type:ty => $variant:ident, $name:literal;)*) => {$(
        impl Reflect for $type {
            const SHAPE: &'static Shape = &Shape::$variant;

            fn to_value(&self) -> Value {
                Value::$variant(self.clone())
            }

            fn apply(&mut self, value: Value) -> Result<(), ReflectError> {
                match value {
                    Value::$variant(value) => *self = value,
                    other => return Err(ReflectError::mismatch($name, &other)),
                }
                Ok(())
            }
        }
    )*};
}

plain! {
    bool => Bool, "true or false";
    String => String, "text";
    Vec2 => Vec2, "two numbers";
    Vec3 => Vec3, "three numbers";
    Vec4 => Vec4, "four numbers";
    Quat => Quat, "a rotation";
    Entity => Entity, "an entity";
}

macro_rules! integers {
    ($($type:ty)*) => {$(
        impl Reflect for $type {
            const SHAPE: &'static Shape = &Shape::Int {
                min: <$type>::MIN as i64,
                max: <$type>::MAX as i64,
            };

            fn to_value(&self) -> Value {
                Value::Int(i64::from(*self))
            }

            fn apply(&mut self, value: Value) -> Result<(), ReflectError> {
                let Value::Int(number) = value else {
                    return Err(ReflectError::mismatch("a whole number", &value));
                };
                *self = number.try_into().map_err(|_| {
                    let (min, max) = (<$type>::MIN, <$type>::MAX);
                    ReflectError::new(format!("{number} is not between {min} and {max}"))
                })?;
                Ok(())
            }
        }
    )*};
}

integers!(u8 u16 u32 i8 i16 i32 i64);

macro_rules! floats {
    ($($type:ty => $shape:ident;)*) => {$(
        impl Reflect for $type {
            const SHAPE: &'static Shape = &Shape::$shape;

            fn to_value(&self) -> Value {
                Value::Float(f64::from(*self))
            }

            fn apply(&mut self, value: Value) -> Result<(), ReflectError> {
                *self = match value {
                    Value::Float(number) => number as $type,
                    Value::Int(number) => number as $type,
                    other => return Err(ReflectError::mismatch("a number", &other)),
                };
                Ok(())
            }
        }
    )*};
}

floats! {
    f32 => F32;
    f64 => F64;
}

impl<T: Reflect> Reflect for Option<T> {
    const SHAPE: &'static Shape = &Shape::Option(T::SHAPE);

    fn to_value(&self) -> Value {
        Value::Option(self.as_ref().map(|inner| Box::new(inner.to_value())))
    }

    fn apply(&mut self, value: Value) -> Result<(), ReflectError> {
        *self = match value {
            Value::Option(None) => None,
            Value::Option(Some(inner)) => Some(T::from_value(*inner)?),
            other => return Err(ReflectError::mismatch("an optional value", &other)),
        };
        Ok(())
    }
}

impl<T: Reflect> Reflect for Vec<T> {
    const SHAPE: &'static Shape = &Shape::List(T::SHAPE);

    fn to_value(&self) -> Value {
        Value::List(self.iter().map(T::to_value).collect())
    }

    fn apply(&mut self, value: Value) -> Result<(), ReflectError> {
        let Value::List(items) = value else {
            return Err(ReflectError::mismatch("a list", &value));
        };
        *self = (0..)
            .zip(items)
            .map(|(i, item): (usize, _)| {
                T::from_value(item).map_err(|error| error.inside(i.to_string()))
            })
            .collect::<Result<_, _>>()?;
        Ok(())
    }
}

impl<T: Reflect> Reflect for BTreeMap<String, T> {
    const SHAPE: &'static Shape = &Shape::Map(T::SHAPE);

    fn to_value(&self) -> Value {
        let items = self
            .iter()
            .map(|(name, item)| (name.clone(), item.to_value()));
        Value::Map(items.collect())
    }

    fn apply(&mut self, value: Value) -> Result<(), ReflectError> {
        let Value::Map(items) = value else {
            return Err(ReflectError::mismatch("named values", &value));
        };
        *self = items
            .into_iter()
            .map(|(name, item)| match T::from_value(item) {
                Ok(item) => Ok((name, item)),
                Err(error) => Err(error.inside(name)),
            })
            .collect::<Result<_, _>>()?;
        Ok(())
    }
}
