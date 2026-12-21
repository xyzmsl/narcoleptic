use std::{collections::BTreeSet, fmt::Write};

use narcoleptic_ecs::{Registry, Shape};

use crate::var::is_plain;

const FIXED: &str = include_str!("../../kits/narcoleptic.d.ts");

pub fn declarations(registry: &Registry) -> String {
    let mut types = String::new();
    let mut known = BTreeSet::new();
    let mut parts = String::new();
    let mut components = String::new();
    for info in registry.iter() {
        let name = info.name;
        let shape = describe(info.shape, &mut known, &mut types);
        let given = match info.shape {
            Shape::Struct { .. } => format!("Partial<{shape}>"),
            _ => shape.clone(),
        };
        let _ = writeln!(parts, "    get {name}(): {shape};");
        let _ = writeln!(parts, "    set {name}(value: {given} | null);");
        let _ = writeln!(components, "    {name}?: {given};");
    }
    format!(
        "{FIXED}
{types}declare class Entity {{
    private constructor();
    exists(): boolean;
    position(): Vector;
    rotation(): Rotation;
    eyes(): Vector;
    input(): Input | null;
    send(name: string, data?: any, player?: Entity): void;
    destroy(): void;
{parts}}}

interface Components {{
{components}}}
"
    )
}

fn describe(shape: &Shape, known: &mut BTreeSet<&'static str>, types: &mut String) -> String {
    match shape {
        Shape::Bool => "boolean".into(),
        Shape::Int { .. } | Shape::F32 | Shape::F64 => "number".into(),
        Shape::String => "string".into(),
        Shape::Vec2 | Shape::Vec4 => "number[]".into(),
        Shape::Vec3 => "Vector".into(),
        Shape::Quat => "Rotation".into(),
        Shape::Entity => "Entity".into(),
        Shape::Option(inner) => format!("{} | null", describe(inner, known, types)),
        Shape::List(inner) => format!("({})[]", describe(inner, known, types)),
        Shape::Map(_) => "any".into(),
        Shape::Enum { variants, .. } if is_plain(variants) => "any".into(),
        Shape::Struct { name, fields, .. } => {
            if known.insert(name) {
                let mut text = format!("interface {name} {{\n");
                for field in *fields {
                    let inner = describe(field.shape, known, types);
                    let _ = writeln!(text, "    {}: {inner};", field.name);
                }
                let _ = writeln!(types, "{text}}}\n");
            }
            (*name).into()
        }
        Shape::Enum { name, variants, .. } => {
            if known.insert(name) {
                let choices: Vec<String> = variants
                    .iter()
                    .map(|variant| match variant.payload {
                        None => format!("\"{}\"", variant.name),
                        Some(payload) => {
                            format!(
                                "{{ {}: {} }}",
                                variant.name,
                                describe(payload, known, types)
                            )
                        }
                    })
                    .collect();
                let _ = writeln!(types, "type {name} = {};\n", choices.join(" | "));
            }
            (*name).into()
        }
    }
}
