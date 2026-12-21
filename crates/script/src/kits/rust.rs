use std::{collections::BTreeSet, fmt::Write};

use narcoleptic_ecs::{Registry, Shape, Value};

use super::sorted;
use crate::var::is_plain;

pub fn rust_parts(registry: &Registry) -> String {
    let mut text = "use std::collections::BTreeMap;\n\nuse super::*;\n".to_owned();
    let mut known = BTreeSet::new();
    for info in sorted(registry) {
        let name = info.name;
        let default = info.default_value();
        match info.shape {
            Shape::Struct { .. } => declare(info.shape, Some(&default), &mut known, &mut text),
            shape => {
                let inner = describe(shape, &mut known, &mut text);
                let _ = write!(
                    text,
                    "
#[derive(Debug, Clone, Default, PartialEq)]
pub struct {name}(pub {inner});

impl Convert for {name} {{
    fn to_value(&self) -> Value {{
        self.0.to_value()
    }}

    fn from_value(value: &Value) -> Option<Self> {{
        Convert::from_value(value).map(Self)
    }}
}}
"
                );
                if inner == "String" {
                    let _ = write!(
                        text,
                        "
impl From<&str> for {name} {{
    fn from(text: &str) -> Self {{
        Self(text.to_owned())
    }}
}}
"
                    );
                }
            }
        }
        let _ = write!(
            text,
            "\nimpl Part for {name} {{\n    const NAME: &'static str = \"{name}\";\n}}\n"
        );
    }
    text
}

fn describe(
    shape: &'static Shape,
    known: &mut BTreeSet<&'static str>,
    text: &mut String,
) -> String {
    match shape {
        Shape::Bool => "bool".into(),
        Shape::Int { .. } => "i64".into(),
        Shape::F32 => "f32".into(),
        Shape::F64 => "f64".into(),
        Shape::String => "String".into(),
        Shape::Vec2 => "[f32; 2]".into(),
        Shape::Vec3 => "Vector".into(),
        Shape::Vec4 => "[f32; 4]".into(),
        Shape::Quat => "Rotation".into(),
        Shape::Entity => "Option<Entity>".into(),
        Shape::Option(inner) => format!("Option<{}>", describe(inner, known, text)),
        Shape::List(inner) => format!("Vec<{}>", describe(inner, known, text)),
        Shape::Map(inner) => format!("BTreeMap<String, {}>", describe(inner, known, text)),
        Shape::Enum { variants, .. } if is_plain(variants) => "Value".into(),
        Shape::Struct { name, .. } | Shape::Enum { name, .. } => {
            declare(shape, None, known, text);
            (*name).to_owned()
        }
    }
}

fn declare(
    shape: &'static Shape,
    default: Option<&Value>,
    known: &mut BTreeSet<&'static str>,
    text: &mut String,
) {
    match shape {
        Shape::Struct { name, fields, .. } => {
            if !known.insert(name) {
                return;
            }
            let types: Vec<(&str, String)> = fields
                .iter()
                .map(|field| (field.name, describe(field.shape, known, text)))
                .collect();
            let _ = write!(
                text,
                "\n#[derive(Debug, Clone, PartialEq)]\npub struct {name} {{\n"
            );
            for (field, inner) in &types {
                let _ = writeln!(text, "    pub {field}: {inner},");
            }
            let _ = write!(
                text,
                "}}\n\nimpl Default for {name} {{\n    fn default() -> Self {{\n        Self {{\n"
            );
            for field in *fields {
                let value = match default {
                    Some(Value::Struct(values)) => values
                        .iter()
                        .find(|(name, _)| *name == field.name)
                        .map(|(_, value)| literal(value, field.shape)),
                    _ => None,
                };
                let value = value.unwrap_or_else(|| "Default::default()".into());
                let _ = writeln!(text, "            {}: {value},", field.name);
            }
            let _ = write!(
                text,
                "        }}\n    }}\n}}\n\nimpl Convert for {name} {{\n    fn to_value(&self) -> \
                 Value {{\n        Value::table([\n"
            );
            for field in *fields {
                let _ = writeln!(
                    text,
                    "            (\"{0}\", self.{0}.to_value()),",
                    field.name
                );
            }
            let _ = write!(
                text,
                "        ])\n    }}\n\n    fn from_value(value: &Value) -> Option<Self> {{\n        \
                 Some(Self {{\n"
            );
            for field in *fields {
                let _ = writeln!(
                    text,
                    "            {0}: Convert::from_value(&value[\"{0}\"])?,",
                    field.name
                );
            }
            text.push_str("        })\n    }\n}\n");
        }
        Shape::Enum { name, variants, .. } => {
            if !known.insert(name) {
                return;
            }
            let payloads: Vec<Option<String>> = variants
                .iter()
                .map(|variant| variant.payload.map(|shape| describe(shape, known, text)))
                .collect();
            let _ = write!(
                text,
                "\n#[derive(Debug, Clone, PartialEq)]\npub enum {name} {{\n"
            );
            for (variant, payload) in variants.iter().zip(&payloads) {
                let payload = payload.as_ref().map(|payload| format!("({payload})"));
                let _ = writeln!(text, "    {}{},", variant.name, payload.unwrap_or_default());
            }
            let _ = write!(
                text,
                "}}\n\nimpl Convert for {name} {{\n    fn to_value(&self) -> Value {{\n        \
                 match self {{\n"
            );
            for variant in *variants {
                let line = match variant.payload {
                    None => format!("Self::{0} => \"{0}\".into(),", variant.name),
                    Some(_) => format!(
                        "Self::{0}(inner) => Value::table([(\"{0}\", inner.to_value())]),",
                        variant.name
                    ),
                };
                let _ = writeln!(text, "            {line}");
            }
            text.push_str(
                "        }\n    }\n\n    fn from_value(value: &Value) -> Option<Self> {\n",
            );
            for variant in *variants {
                let line = match variant.payload {
                    None => format!(
                        "if value.text() == \"{0}\" {{\n            return Some(Self::{0});",
                        variant.name
                    ),
                    Some(_) => format!(
                        "if !value[\"{0}\"].is_nothing() {{\n            return \
                         Convert::from_value(&value[\"{0}\"]).map(Self::{0});",
                        variant.name
                    ),
                };
                let _ = writeln!(text, "        {line}\n        }}");
            }
            text.push_str("        None\n    }\n}\n");
        }
        _ => {}
    }
}

fn literal(value: &Value, shape: &Shape) -> String {
    let numbers = |numbers: &[f32]| {
        let numbers: Vec<String> = numbers.iter().map(|number| format!("{number:?}")).collect();
        numbers.join(", ")
    };
    match (value, shape) {
        (Value::Bool(value), _) => value.to_string(),
        (Value::Int(value), _) => value.to_string(),
        (Value::Float(value), Shape::F32) => format!("{:?}", *value as f32),
        (Value::Float(value), _) => format!("{value:?}"),
        (Value::String(value), _) => format!("{value:?}.to_owned()"),
        (Value::Vec2(value), _) => format!("[{}]", numbers(&value.to_array())),
        (Value::Vec4(value), _) => format!("[{}]", numbers(&value.to_array())),
        (Value::Vec3(value), _) => format!("vector({})", numbers(&value.to_array())),
        (Value::Quat(value), _) => {
            let [x, y, z, w] = value.to_array();
            format!("Rotation {{ x: {x:?}, y: {y:?}, z: {z:?}, w: {w:?} }}")
        }
        (Value::Option(Some(value)), Shape::Option(shape)) => {
            format!("Some({})", literal(value, shape))
        }
        (Value::Struct(values), Shape::Struct { name, fields, .. }) => {
            let parts = values.iter().zip(*fields);
            let parts = parts
                .map(|((name, value), field)| format!("{name}: {}", literal(value, field.shape)));
            format!("{name} {{ {} }}", parts.collect::<Vec<_>>().join(", "))
        }
        (Value::Enum(variant, payload), Shape::Enum { name, variants, .. }) => {
            let shape = variants.iter().find(|known| known.name == *variant);
            match (payload, shape.and_then(|variant| variant.payload)) {
                (Some(payload), Some(shape)) => {
                    format!("{name}::{variant}({})", literal(payload, shape))
                }
                _ => format!("{name}::{variant}"),
            }
        }
        _ => "Default::default()".into(),
    }
}
