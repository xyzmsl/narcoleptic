use glam::Vec3;
use mlua::{Error, Function, Lua, MultiValue, Result, Table, Value as Script};
use narcoleptic_ecs::Entity;

use crate::{
    api::Handle,
    convert::{from_vector, unknown},
    host::{Host, Key, Side},
};

const DEEPEST: usize = 24;
const MOST_ELEMENTS: usize = 2000;
const MOST_PANELS: usize = 200;
const LONGEST_TEXT: usize = 4000;
const KINDS: [&str; 10] = [
    "column", "row", "grid", "stack", "text", "button", "bar", "image", "space", "slider",
];
const STYLES: [&str; 13] = [
    "width",
    "height",
    "gap",
    "padding",
    "color",
    "background",
    "radius",
    "size",
    "align",
    "disabled",
    "columns",
    "wrap",
    "opacity",
];
const OPTIONS: [&str; 7] = ["at", "over", "offset", "margin", "menu", "cancelled", "dim"];
const PLACES: [(&str, [f32; 2]); 9] = [
    ("center", [0.5, 0.5]),
    ("top", [0.5, 0.0]),
    ("bottom", [0.5, 1.0]),
    ("left", [0.0, 0.5]),
    ("right", [1.0, 0.5]),
    ("top left", [0.0, 0.0]),
    ("top right", [1.0, 0.0]),
    ("bottom left", [0.0, 1.0]),
    ("bottom right", [1.0, 1.0]),
];

#[derive(Debug, Clone, PartialEq)]
pub struct Panel {
    pub owner: Option<Key>,
    pub element: Element,
    pub at: [f32; 2],
    pub over: Option<Entity>,
    pub offset: Vec3,
    pub margin: f32,
    pub menu: bool,
    pub cancelled: Option<Function>,
    pub dim: f32,
    pub order: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    pub kind: Kind,
    pub style: Style,
    pub children: Vec<Element>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Column,
    Row,
    Grid(usize),
    Stack,
    Text(String),
    Button(Function),
    Bar(f32),
    Image(String),
    Space,
    Slider(f32, Function),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Style {
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub gap: Option<f32>,
    pub padding: Option<f32>,
    pub color: Option<[f32; 4]>,
    pub background: Option<[f32; 4]>,
    pub radius: Option<f32>,
    pub size: Option<f32>,
    pub align: Option<f32>,
    pub opacity: Option<f32>,
    pub wrap: bool,
    pub disabled: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UiEvent {
    pub panel: String,
    pub path: Vec<usize>,
    pub change: UiChange,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UiChange {
    Clicked,
    Moved(f32),
    Cancelled,
}

impl Element {
    pub fn find(&self, path: &[usize]) -> Option<&Self> {
        match path {
            [] => Some(self),
            [first, rest @ ..] => self.children.get(*first)?.find(rest),
        }
    }
}

pub fn install(lua: &Lua) -> Result<Table> {
    let table = lua.create_table()?;
    for kind in KINDS {
        let make = lua.create_function(move |lua, arguments: MultiValue| {
            let mut arguments = arguments.into_iter();
            let element = lua.create_table()?;
            element.raw_set("kind", kind)?;
            match kind {
                "column" | "row" | "grid" | "stack" => {}
                "button" | "slider" => {
                    element.raw_set("value", arguments.next())?;
                    let name = if kind == "button" {
                        "clicked"
                    } else {
                        "changed"
                    };
                    element.raw_set(name, arguments.next())?;
                }
                _ => element.raw_set("value", arguments.next())?,
            }
            match arguments.next() {
                None | Some(Script::Nil) => {}
                Some(Script::Table(more)) => {
                    for pair in more.pairs::<Script, Script>() {
                        let (key, value) = pair?;
                        element.raw_set(key, value)?;
                    }
                }
                Some(other) => {
                    return Err(Error::runtime(format!(
                        "ui.{kind} expected a table, found {}",
                        other.type_name()
                    )));
                }
            }
            Ok(element)
        })?;
        table.raw_set(kind, make)?;
    }
    table.raw_set("show", lua.create_function(show)?)?;
    table.raw_set(
        "hide",
        lua.create_function(|lua, name: String| {
            client(lua)?.panels.borrow_mut().remove(&name);
            Ok(())
        })?,
    )?;
    Ok(table)
}

fn client(lua: &Lua) -> Result<std::rc::Rc<Host>> {
    let host = Host::of(lua)?;
    if host.side == Side::Client {
        Ok(host)
    } else {
        Err(Error::runtime("only client scripts have a screen"))
    }
}

fn show(lua: &Lua, (name, element, options): (String, Table, Option<Table>)) -> Result<()> {
    let host = client(lua)?;
    let mut left = MOST_ELEMENTS;
    let mut panel = Panel {
        owner: host.running.borrow().clone(),
        element: read(&element, DEEPEST, &mut left)?,
        at: [0.5, 0.5],
        over: None,
        offset: Vec3::ZERO,
        margin: 24.0,
        menu: false,
        cancelled: None,
        dim: 0.0,
        order: 0,
    };
    for pair in options.iter().flat_map(Table::pairs::<String, Script>) {
        let (key, value) = pair?;
        match key.as_str() {
            "at" => {
                let Script::String(place) = &value else {
                    return wrong(&key, "text");
                };
                let place = place.to_str()?;
                let found = PLACES.iter().find(|(name, _)| *name == &*place);
                let known = PLACES.map(|(name, _)| name);
                panel.at = found.ok_or_else(|| unknown(&place, &known))?.1;
            }
            "over" => match &value {
                Script::UserData(data) if data.is::<Handle>() => {
                    panel.over = Some(data.borrow::<Handle>()?.0);
                }
                _ => return wrong(&key, "an entity"),
            },
            "offset" => match value {
                Script::Vector(offset) => panel.offset = from_vector(offset),
                _ => return wrong(&key, "a vector"),
            },
            "margin" => panel.margin = number(&key, &value)?,
            "dim" => panel.dim = number(&key, &value)?.clamp(0.0, 1.0),
            "menu" => panel.menu = value == Script::Boolean(true),
            "cancelled" => match value {
                Script::Function(call) => panel.cancelled = Some(call),
                _ => return wrong(&key, "a function"),
            },
            _ => return Err(unknown(&key, &OPTIONS)),
        }
    }
    let mut panels = host.panels.borrow_mut();
    if panels.len() >= MOST_PANELS && !panels.contains_key(&name) {
        return Err(Error::runtime(format!(
            "there are already {MOST_PANELS} things on the screen"
        )));
    }
    let newest = panels.values().map(|panel| panel.order).max();
    let known = panels.get(&name).filter(|known| known.menu == panel.menu);
    panel.order = known.map_or(newest.map_or(0, |newest| newest + 1), |known| known.order);
    panels.insert(name, panel);
    Ok(())
}

fn wrong<T>(name: &str, wanted: &str) -> Result<T> {
    Err(Error::runtime(format!("{name} has to be {wanted}")))
}

fn number(name: &str, value: &Script) -> Result<f32> {
    let number = match value {
        Script::Number(number) => *number as f32,
        Script::Integer(number) => *number as f32,
        _ => return wrong(name, "a number"),
    };
    if number.is_finite() && number.abs() < 1e5 {
        Ok(number)
    } else {
        wrong(name, "a usable number")
    }
}

fn function(name: &str, value: &Script) -> Result<Function> {
    match value {
        Script::Function(function) => Ok(function.clone()),
        _ => wrong(name, "a function"),
    }
}

fn color(name: &str, value: &Script) -> Result<[f32; 4]> {
    match value {
        Script::Vector(color) => {
            let [r, g, b] = from_vector(*color).to_array();
            Ok([r, g, b, 1.0].map(|part| part.clamp(0.0, 1.0)))
        }
        Script::String(text) => {
            let text = text.to_str()?;
            let digits = text.strip_prefix('#').unwrap_or("");
            let full = if digits.len() == 6 {
                format!("{digits}ff")
            } else {
                digits.to_owned()
            };
            match u32::from_str_radix(&full, 16) {
                Ok(code) if full.len() == 8 => {
                    Ok(code.to_be_bytes().map(|part| f32::from(part) / 255.0))
                }
                _ => wrong(name, "a color such as \"#ff8800\""),
            }
        }
        _ => wrong(name, "a vector or a color such as \"#ff8800\""),
    }
}

fn read(table: &Table, deeper: usize, left: &mut usize) -> Result<Element> {
    *left = left
        .checked_sub(1)
        .ok_or_else(|| Error::runtime("there are too many elements"))?;
    let deeper = deeper
        .checked_sub(1)
        .ok_or_else(|| Error::runtime("the elements are nested too deeply"))?;
    let kind: Option<String> = table.raw_get("kind")?;
    let kind = kind.ok_or_else(|| {
        Error::runtime("this is no element. Make one with ui.column, ui.text and so on")
    })?;
    let value: Script = table.raw_get("value")?;
    let mut style = Style::default();
    let mut columns = 1;
    for pair in table.pairs::<Script, Script>() {
        let (key, value) = pair?;
        let Script::String(key) = key else { continue };
        let key = key.to_str()?;
        match &*key {
            "kind" | "value" | "clicked" | "changed" => {}
            "width" => style.width = Some(number(&key, &value)?.max(0.0)),
            "height" => style.height = Some(number(&key, &value)?.max(0.0)),
            "gap" => style.gap = Some(number(&key, &value)?.max(0.0)),
            "padding" => style.padding = Some(number(&key, &value)?.max(0.0)),
            "radius" => style.radius = Some(number(&key, &value)?.max(0.0)),
            "size" => style.size = Some(number(&key, &value)?.clamp(1.0, 500.0)),
            "opacity" => style.opacity = Some(number(&key, &value)?.clamp(0.0, 1.0)),
            "columns" => columns = number(&key, &value)?.max(1.0) as usize,
            "color" => style.color = Some(color(&key, &value)?),
            "background" => style.background = Some(color(&key, &value)?),
            "disabled" => style.disabled = value == Script::Boolean(true),
            "wrap" => style.wrap = value == Script::Boolean(true),
            "align" => {
                let Script::String(place) = &value else {
                    return wrong(&key, "text");
                };
                style.align = Some(match &*place.to_str()? {
                    "left" | "top" => 0.0,
                    "center" => 0.5,
                    "right" | "bottom" => 1.0,
                    other => {
                        let known = ["left", "top", "center", "right", "bottom"];
                        return Err(unknown(other, &known));
                    }
                });
            }
            _ => return Err(unknown(&key, &STYLES)),
        }
    }
    let mut found = Vec::new();
    for pair in table.pairs::<Script, Script>() {
        match pair? {
            (Script::Integer(place), child) => found.push((place as f64, child)),
            (Script::Number(place), child) => found.push((place, child)),
            _ => {}
        }
    }
    found.sort_by(|(a, _), (b, _)| a.total_cmp(b));
    let mut children = Vec::new();
    for (_, child) in found {
        match child {
            Script::Table(child) => children.push(read(&child, deeper, left)?),
            Script::Boolean(false) => {}
            other => {
                return Err(Error::runtime(format!(
                    "expected an element, found {}",
                    other.type_name()
                )));
            }
        }
    }
    let text = |value: &Script| -> Result<String> {
        match value {
            Script::String(_) | Script::Number(_) | Script::Integer(_) | Script::Boolean(_) => {
                Ok(value.to_string()?.chars().take(LONGEST_TEXT).collect())
            }
            _ => wrong("the text", "text"),
        }
    };
    let kind = match kind.as_str() {
        "column" => Kind::Column,
        "row" => Kind::Row,
        "grid" => Kind::Grid(columns),
        "stack" => Kind::Stack,
        "text" => Kind::Text(text(&value)?),
        "bar" => Kind::Bar(number("the value", &value)?.clamp(0.0, 1.0)),
        "image" => Kind::Image(text(&value)?),
        "space" => {
            let size = number("the size", &value)?.max(0.0);
            style.width = style.width.or(Some(size));
            style.height = style.height.or(Some(size));
            Kind::Space
        }
        "button" => {
            let inside = match &value {
                Script::Table(inside) => read(inside, deeper, left)?,
                value => Element {
                    kind: Kind::Text(text(value)?),
                    style: Style {
                        size: style.size,
                        color: style.color,
                        ..Default::default()
                    },
                    children: Vec::new(),
                },
            };
            children.insert(0, inside);
            Kind::Button(function("clicked", &table.raw_get("clicked")?)?)
        }
        "slider" => Kind::Slider(
            number("the value", &value)?.clamp(0.0, 1.0),
            function("changed", &table.raw_get("changed")?)?,
        ),
        other => return Err(unknown(other, &KINDS)),
    };
    Ok(Element {
        kind,
        style,
        children,
    })
}
