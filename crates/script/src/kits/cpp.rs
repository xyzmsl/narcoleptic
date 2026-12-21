use std::{collections::BTreeSet, fmt::Write};

use narcoleptic_ecs::{Registry, Shape, Value, Variant};

use super::sorted;
use crate::var::is_plain;

pub fn cpp_parts(registry: &Registry) -> String {
    let mut text = "#pragma once\n\nnamespace narcoleptic {\n".to_owned();
    let mut known = BTreeSet::new();
    for info in sorted(registry) {
        let name = info.name;
        if let Shape::Struct { .. } = info.shape {
            let default = info.default_value();
            declare(info.shape, Some(&default), &mut known, &mut text);
            continue;
        }
        let inner = describe(info.shape, &mut known, &mut text);
        let _ = write!(
            text,
            "
struct {name} {{
    static constexpr const char *NAME = \"{name}\";
    {inner} value{{}};

    Value write() const {{ return to_value(value); }}
    void read(const Value &from) {{ from_value(from, value); }}
}};
"
        );
    }
    text + "\n}\n"
}

fn is_simple(variants: &[Variant]) -> bool {
    variants.iter().all(|variant| variant.payload.is_none())
}

fn describe(
    shape: &'static Shape,
    known: &mut BTreeSet<&'static str>,
    text: &mut String,
) -> String {
    match shape {
        Shape::Bool => "bool".into(),
        Shape::Int { .. } => "long long".into(),
        Shape::F32 => "float".into(),
        Shape::F64 => "double".into(),
        Shape::String => "String".into(),
        Shape::Vec2 | Shape::Vec4 => "List<float>".into(),
        Shape::Vec3 => "Vector".into(),
        Shape::Quat => "Rotation".into(),
        Shape::Entity => "Entity".into(),
        Shape::Option(inner) => format!("Maybe<{}>", describe(inner, known, text)),
        Shape::List(inner) => format!("List<{}>", describe(inner, known, text)),
        Shape::Map(_) => "Value".into(),
        Shape::Enum { variants, .. } if is_plain(variants) => "Value".into(),
        Shape::Struct { name, .. } | Shape::Enum { name, .. } => {
            declare(shape, None, known, text);
            format!("narcoleptic::{name}")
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
            let types: Vec<String> = fields
                .iter()
                .map(|field| describe(field.shape, known, text))
                .collect();
            let _ = write!(
                text,
                "\nstruct {name} {{\n    static constexpr const char *NAME = \"{name}\";\n"
            );
            for (field, inner) in fields.iter().zip(&types) {
                let value = match default {
                    Some(Value::Struct(values)) => values
                        .iter()
                        .find(|(name, _)| *name == field.name)
                        .and_then(|(_, value)| literal(value, field.shape)),
                    _ => None,
                };
                let value = value.map_or("{}".to_owned(), |value| format!(" = {value}"));
                let _ = writeln!(text, "    {inner} {}{value};", field.name);
            }
            text.push_str("\n    Value write() const {\n        Value table = Value::table();\n");
            for field in *fields {
                let _ = writeln!(
                    text,
                    "        table.set(\"{0}\", to_value({0}));",
                    field.name
                );
            }
            text.push_str("        return table;\n    }\n    void read(const Value &from) {\n");
            for field in *fields {
                let _ = writeln!(text, "        from_value(from[\"{0}\"], {0});", field.name);
            }
            text.push_str("    }\n};\n");
        }
        Shape::Enum {
            name,
            variants,
            names,
        } => {
            if !known.insert(name) {
                return;
            }
            if is_simple(variants) {
                let _ = write!(
                    text,
                    "
enum class {name} {{ {} }};
inline constexpr const char *{name}_names[] = {{\"{}\"}};
inline Value to_value({name} value) {{ return {name}_names[int(value)]; }}
inline void from_value(const Value &value, {name} &out) {{
    for (int i = 0; i < {}; i++)
        if (value.text() == {name}_names[i]) out = {name}(i);
}}
",
                    names.join(", "),
                    names.join("\", \""),
                    names.len()
                );
                return;
            }
            let payloads: Vec<Option<String>> = variants
                .iter()
                .map(|variant| variant.payload.map(|shape| describe(shape, known, text)))
                .collect();
            let _ = write!(text, "\nstruct {name} {{\n    Value value;\n\n");
            for (variant, payload) in variants.iter().zip(&payloads) {
                let variant = variant.name;
                let line = match payload {
                    None => {
                        format!("static {name} {variant}() {{ return {{Value(\"{variant}\")}}; }}")
                    }
                    Some(inner) => format!(
                        "static {name} {variant}({inner} inner) {{\n        return \
                         {{Value::table({{{{\"{variant}\", to_value(inner)}}}})}};\n    }}"
                    ),
                };
                let _ = writeln!(text, "    {line}");
            }
            text.push_str(
                "
    bool is(const char *name) const { return value.text() == name || !value[name].is_nothing(); }
    const Value &inner(const char *name) const { return value[name]; }
    Value write() const { return value; }
    void read(const Value &from) { value = from; }
};
",
            );
        }
        _ => {}
    }
}

fn literal(value: &Value, shape: &Shape) -> Option<String> {
    let numbers = |numbers: &[f32]| {
        let numbers: Vec<String> = numbers
            .iter()
            .map(|number| format!("{number:?}f"))
            .collect();
        numbers.join(", ")
    };
    Some(match (value, shape) {
        (Value::Bool(value), _) => value.to_string(),
        (Value::Int(value), _) => value.to_string(),
        (Value::Float(value), Shape::F32) => format!("{:?}f", *value as f32),
        (Value::Float(value), _) => format!("{value:?}"),
        (Value::String(value), _) if !value.is_empty() => format!("{value:?}"),
        (Value::Vec2(value), _) => format!("{{{}}}", numbers(&value.to_array())),
        (Value::Vec3(value), _) => format!("{{{}}}", numbers(&value.to_array())),
        (Value::Vec4(value), _) => format!("{{{}}}", numbers(&value.to_array())),
        (Value::Quat(value), _) => format!("{{{}}}", numbers(&value.to_array())),
        (Value::Enum(variant, payload), Shape::Enum { name, variants, .. }) => {
            if is_simple(variants) {
                return Some(format!("narcoleptic::{name}::{variant}"));
            }
            if is_plain(variants) {
                return None;
            }
            let known = variants.iter().find(|known| known.name == *variant);
            match (payload, known.and_then(|variant| variant.payload)) {
                (Some(payload), Some(shape)) => {
                    let inner = literal(payload, shape)?;
                    format!("narcoleptic::{name}::{variant}({inner})")
                }
                _ => format!("narcoleptic::{name}::{variant}()"),
            }
        }
        _ => return None,
    })
}
