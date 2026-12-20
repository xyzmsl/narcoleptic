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
declare class Input
    yaw: number
    pitch: number
    function held(self, name: string): boolean
    function pressed(self, name: string): boolean
    function stick(self, name: string): vector
    function direction(self): vector
    function aim(self): vector
    function set_aim(self, direction: vector): ()
end

declare class Entity
    function exists(self): boolean
    function position(self): vector
    function rotation(self): Rotation
    function eyes(self): vector
    function input(self): Input?
    function send(self, name: string, data: any?, player: Entity?): ()
    function destroy(self): ()
";

const LIBRARIES: &str = "
export type Script = {
    entity: Entity,
    [string]: any,
}

export type Mover = {
    entity: Entity,
    position: vector,
    velocity: vector,
    grounded: boolean,
    rotation: Rotation,
    state: { [string]: any },
    walk: (self: Mover, velocity: vector, acceleration: number) -> (),
    fall: (self: Mover, scale: number?) -> (),
    jump: (self: Mover, height: number) -> (),
    turn: (self: Mover, direction: vector, degrees_per_second: number?) -> (),
    [string]: any,
}

export type Search = {
    ignore: (Entity | { Entity })?,
    radius: number?,
    seen_by: Entity?,
}

export type Hit = {
    entity: Entity,
    position: vector,
    normal: vector,
    distance: number,
}

export type Style = {
    width: number?,
    height: number?,
    gap: number?,
    padding: number?,
    color: (vector | string)?,
    background: (vector | string)?,
    radius: number?,
    size: number?,
    align: (\"left\" | \"top\" | \"center\" | \"right\" | \"bottom\")?,
    opacity: number?,
    wrap: boolean?,
    disabled: boolean?,
    columns: number?,
    [number]: Element | false,
}

export type Element = Style & { kind: string }

export type Placement = {
    at: string?,
    over: Entity?,
    offset: vector?,
    margin: number?,
    menu: boolean?,
    cancelled: (() -> ())?,
    dim: number?,
}

declare world: {
    spawn: (components: Components) -> Entity,
    find: (name: string) -> Entity?,
    each: (component: string) -> { Entity },
    players: () -> { Entity },
    player: () -> Entity?,
    time: () -> number,
    gravity: () -> number,
    cast: (from: vector, direction: vector, distance: number, search: Search?) -> Hit?,
    near: (position: vector, radius: number, search: Search?) -> { Entity },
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

declare input: Input

declare camera: {
    set: (position: vector, rotation: Rotation, degrees: number?) -> (),
    position: () -> vector,
    rotation: () -> Rotation,
}

declare game: {
    memory: { [string]: any },
    load: (scene: string) -> (),
    scene: () -> string,
    quit: () -> (),
}

declare save: {
    write: (name: string, version: number, data: any) -> (),
    read: (name: string) -> (any, number?),
    list: () -> { string },
    delete: (name: string) -> (),
}

declare ui: {
    show: (name: string, element: Element, placement: Placement?) -> (),
    hide: (name: string) -> (),
    column: (contents: Style) -> Element,
    row: (contents: Style) -> Element,
    grid: (contents: Style) -> Element,
    stack: (contents: Style) -> Element,
    text: (text: string | number, style: Style?) -> Element,
    button: (label: string | Element, clicked: () -> (), style: Style?) -> Element,
    bar: (value: number, style: Style?) -> Element,
    slider: (value: number, changed: (value: number) -> (), style: Style?) -> Element,
    image: (file: string, style: Style?) -> Element,
    space: (size: number) -> Element,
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
