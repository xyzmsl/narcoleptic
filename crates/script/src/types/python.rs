use std::{collections::BTreeSet, fmt::Write};

use narcoleptic_ecs::{Registry, Shape};

use crate::var::is_plain;

const FIXED: &str = include_str!("../../kits/narcoleptic.pyi");

const ENTITY: &str = "class Entity:
    def exists(self) -> bool: ...
    def position(self) -> Vector: ...
    def rotation(self) -> Rotation: ...
    def eyes(self) -> Vector: ...
    def input(self) -> Input | None: ...
    def send(self, name: str, data: Any = None, player: Entity | None = None) -> None: ...
    def destroy(self) -> None: ...
";

const WORLD: &str = "    @staticmethod
    def find(name: str) -> Entity | None: ...
    @staticmethod
    def each(component: str) -> list[Entity]: ...
    @staticmethod
    def players() -> list[Entity]: ...
    @staticmethod
    def player() -> Entity | None: ...
    @staticmethod
    def time() -> float: ...
    @staticmethod
    def gravity() -> float: ...
    @staticmethod
    def cast(start: Vector, direction: Vector, distance: float, *, ignore: _Entities = ..., radius: float = ..., seen_by: Entity = ...) -> _Hit | None: ...
    @staticmethod
    def near(position: Vector, radius: float, *, ignore: _Entities = ..., seen_by: Entity = ...) -> list[Entity]: ...
";

pub fn stub(registry: &Registry) -> String {
    let mut types = String::new();
    let mut known = BTreeSet::new();
    let mut parts = String::new();
    let mut given = Vec::new();
    for info in registry.iter() {
        let name = info.name;
        let shape = describe(info.shape, &mut known, &mut types);
        let _ = write!(
            parts,
            "    @property
    def {name}(self) -> {shape}: ...
    @{name}.setter
    def {name}(self, value: Any) -> None: ...
"
        );
        given.push(format!("{name}: Any = ..."));
    }
    let given = given.join(", ");
    format!(
        "{FIXED}
{types}{ENTITY}{parts}
class world:
    @staticmethod
    def spawn(*, {given}) -> Entity: ...
{WORLD}"
    )
}

fn describe(shape: &Shape, known: &mut BTreeSet<&'static str>, types: &mut String) -> String {
    match shape {
        Shape::Bool => "bool".into(),
        Shape::Int { .. } => "int".into(),
        Shape::F32 | Shape::F64 => "float".into(),
        Shape::String => "str".into(),
        Shape::Vec2 | Shape::Vec4 => "list[float]".into(),
        Shape::Vec3 => "Vector".into(),
        Shape::Quat => "Rotation".into(),
        Shape::Entity => "Entity".into(),
        Shape::Option(inner) => format!("{} | None", describe(inner, known, types)),
        Shape::List(inner) => format!("list[{}]", describe(inner, known, types)),
        Shape::Map(_) => "Any".into(),
        Shape::Enum { variants, .. } if is_plain(variants) => "Any".into(),
        Shape::Struct { name, fields, .. } => {
            if known.insert(name) {
                let mut text = format!("class _{name}:\n");
                for field in *fields {
                    let inner = describe(field.shape, known, types);
                    let _ = writeln!(text, "    {}: {inner}", field.name);
                }
                if fields.is_empty() {
                    text.push_str("    ...\n");
                }
                let _ = writeln!(types, "{text}");
            }
            format!("_{name}")
        }
        Shape::Enum { variants, .. } => {
            let simple = variants.iter().filter(|variant| variant.payload.is_none());
            let names: Vec<String> = simple
                .map(|variant| format!("\"{}\"", variant.name))
                .collect();
            let mut text = format!("Literal[{}]", names.join(", "));
            if names.len() < variants.len() {
                text += " | dict[str, Any]";
            }
            text
        }
    }
}
