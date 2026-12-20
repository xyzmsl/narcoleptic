use std::{collections::BTreeSet, fmt::Write};

use narcoleptic_ecs::{Registry, Shape};

use crate::convert::is_plain;

const CLASSES: &str = "\
declare class Rotation
    function inverse(self): Rotation
    function forward(self): vector
    function blend(self, other: Rotation, amount: number): Rotation
    __mul: ((Rotation, vector) -> vector) & ((Rotation, Rotation) -> Rotation)
end

";

const ENTITY: &str = "
declare class Entity
    function exists(self): boolean
    function position(self): vector
    function destroy(self): ()
";

const LIBRARIES: &str = "
export type Script = {
    entity: Entity,
    [string]: any,
}

declare world: {
    spawn: (components: Components) -> Entity,
    find: (name: string) -> Entity?,
    each: (component: string) -> { Entity },
    players: () -> { Entity },
    player: () -> Entity?,
    time: () -> number,
}

declare rotation: {
    identity: Rotation,
    around: (axis: vector, degrees: number) -> Rotation,
    towards: (direction: vector) -> Rotation,
}

declare sound: {
    play: (file: string, position: vector, volume: number?) -> (),
}

declare screen: {
    show: (key: string, text: string?) -> (),
}
";

pub fn definitions(registry: &Registry) -> String {
    let mut types = String::new();
    let mut known = BTreeSet::new();
    let mut parts = Vec::new();
    for info in registry.iter() {
        let shape = match info.shape {
            Shape::Struct { .. } | Shape::Enum { .. } => {
                declare(info.shape, &mut known, &mut types)
            }
            shape => describe(shape, &mut known, &mut types),
        };
        parts.push((info.name, shape));
    }
    let mut text = CLASSES.to_owned() + &types + ENTITY;
    for (name, shape) in &parts {
        let _ = writeln!(text, "    {name}: {}", optional(shape));
    }
    text += "end\n\nexport type Components = {\n";
    for (name, shape) in &parts {
        let _ = writeln!(text, "    {name}: {},", optional(shape));
    }
    text + "}\n" + LIBRARIES
}

fn optional(shape: &str) -> String {
    if shape.ends_with('?') {
        shape.to_owned()
    } else {
        format!("{shape}?")
    }
}

fn declare(shape: &Shape, known: &mut BTreeSet<String>, types: &mut String) -> String {
    let (name, text) = match shape {
        Shape::Struct { name, fields, .. } => {
            if known.contains(*name) {
                return (*name).to_owned();
            }
            let mut text = "{\n".to_owned();
            for field in *fields {
                let inner = describe(field.shape, known, types);
                let _ = writeln!(text, "    {}: {},", field.name, optional(&inner));
            }
            (*name, text + "}")
        }
        Shape::Enum { name, variants, .. } => {
            if known.contains(*name) {
                return (*name).to_owned();
            }
            let plain = is_plain(variants);
            let choices: Vec<String> = variants
                .iter()
                .map(|variant| match variant.payload {
                    None => format!("\"{}\"", variant.name),
                    Some(payload) => {
                        let inner = describe(payload, known, types);
                        if plain {
                            inner.trim_end_matches('?').to_owned()
                        } else {
                            format!("{{ {}: {inner} }}", variant.name)
                        }
                    }
                })
                .collect();
            (*name, choices.join(" | "))
        }
        other => return describe(other, known, types),
    };
    known.insert(name.to_owned());
    let _ = writeln!(types, "export type {name} = {text}\n");
    name.to_owned()
}

fn describe(shape: &Shape, known: &mut BTreeSet<String>, types: &mut String) -> String {
    match shape {
        Shape::Bool => "boolean".into(),
        Shape::Int { .. } | Shape::F32 | Shape::F64 => "number".into(),
        Shape::String => "string".into(),
        Shape::Vec2 | Shape::Vec4 => "{ number }".into(),
        Shape::Vec3 => "vector".into(),
        Shape::Quat => "Rotation".into(),
        Shape::Entity => "Entity?".into(),
        Shape::Option(inner) => optional(&describe(inner, known, types)),
        Shape::List(inner) => format!("{{ {} }}", describe(inner, known, types)),
        Shape::Map(inner) => format!("{{ [string]: {} }}", describe(inner, known, types)),
        Shape::Struct { .. } | Shape::Enum { .. } => declare(shape, known, types),
    }
}
