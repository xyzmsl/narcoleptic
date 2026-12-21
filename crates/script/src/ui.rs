use std::collections::BTreeSet;

use glam::Vec3;
use narcoleptic_ecs::Entity;

use crate::{
    host::{Host, Key, Side},
    language::Language,
    problem::{Result, problem, unknown},
    var::{Call, Var},
};

const DEEPEST: usize = 24;
const MOST_ELEMENTS: usize = 2000;
const MOST_PANELS: usize = 200;
const LONGEST_TEXT: usize = 4000;
pub const KINDS: [&str; 10] = [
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
    pub language: Language,
    pub element: Element,
    pub at: [f32; 2],
    pub over: Option<Entity>,
    pub offset: Vec3,
    pub margin: f32,
    pub menu: bool,
    pub cancelled: Option<Call>,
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
    Button(Call),
    Bar(f32),
    Image(String),
    Space,
    Slider(f32, Call),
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

impl Panel {
    pub(crate) fn functions(&self, found: &mut BTreeSet<u32>) {
        if let Some(Call::Other(id)) = self.cancelled {
            found.insert(id);
        }
        self.element.functions(found);
    }
}

impl Element {
    fn functions(&self, found: &mut BTreeSet<u32>) {
        if let Kind::Button(Call::Other(id)) | Kind::Slider(_, Call::Other(id)) = self.kind {
            found.insert(id);
        }
        for child in &self.children {
            child.functions(found);
        }
    }

    pub fn find(&self, path: &[usize]) -> Option<&Self> {
        match path {
            [] => Some(self),
            [first, rest @ ..] => self.children.get(*first)?.find(rest),
        }
    }
}

pub fn hide(host: &Host, name: &str) -> Result<()> {
    client(host)?;
    host.panels.borrow_mut().remove(name);
    Ok(())
}

fn client(host: &Host) -> Result<()> {
    if host.side == Side::Client {
        Ok(())
    } else {
        Err(problem("only client scripts have a screen"))
    }
}

pub fn show(host: &Host, name: &str, element: &Var, options: &Var) -> Result<()> {
    client(host)?;
    let mut left = MOST_ELEMENTS;
    let mut panel = Panel {
        owner: host.running.borrow().clone(),
        language: host.language.get(),
        element: read(element, DEEPEST, &mut left)?,
        at: [0.5, 0.5],
        over: None,
        offset: Vec3::ZERO,
        margin: 24.0,
        menu: false,
        cancelled: None,
        dim: 0.0,
        order: 0,
    };
    let options = match options {
        Var::Nil => None,
        options => Some(options.table()?),
    };
    for (key, value) in options.into_iter().flatten() {
        match key.as_str() {
            "at" => {
                let place = place(key, value)?;
                let found = PLACES.iter().find(|(name, _)| *name == place);
                let known = PLACES.map(|(name, _)| name);
                panel.at = found.ok_or_else(|| unknown(place, &known))?.1;
            }
            "over" => match value {
                Var::Entity(entity) => panel.over = Some(*entity),
                Var::Nil => {}
                _ => return wrong(key, "an entity"),
            },
            "offset" => match value {
                Var::Vector(offset) => panel.offset = *offset,
                _ => return wrong(key, "a vector"),
            },
            "margin" => panel.margin = number(key, value)?,
            "dim" => panel.dim = number(key, value)?.clamp(0.0, 1.0),
            "menu" => panel.menu = *value == Var::Bool(true),
            "cancelled" => {
                if *value != Var::Nil {
                    panel.cancelled = Some(function(key, value)?);
                }
            }
            _ => return Err(unknown(key, &OPTIONS)),
        }
    }
    let mut panels = host.panels.borrow_mut();
    if panels.len() >= MOST_PANELS && !panels.contains_key(name) {
        return Err(problem(format!(
            "there are already {MOST_PANELS} things on the screen"
        )));
    }
    let newest = panels.values().map(|panel| panel.order).max();
    let known = panels.get(name).filter(|known| known.menu == panel.menu);
    panel.order = known.map_or(newest.map_or(0, |newest| newest + 1), |known| known.order);
    panels.insert(name.to_owned(), panel);
    Ok(())
}

fn place<'a>(name: &str, value: &'a Var) -> Result<&'a str> {
    match value {
        Var::Text(place) => Ok(place),
        _ => wrong(name, "text"),
    }
}

fn wrong<T>(name: &str, wanted: &str) -> Result<T> {
    Err(problem(format!("{name} has to be {wanted}")))
}

fn number(name: &str, value: &Var) -> Result<f32> {
    match value {
        Var::Number(number) if number.is_finite() && number.abs() < 1e5 => Ok(*number as f32),
        Var::Number(_) => wrong(name, "a usable number"),
        _ => wrong(name, "a number"),
    }
}

fn function(name: &str, value: &Var) -> Result<Call> {
    match value {
        Var::Function(call) => Ok(call.clone()),
        _ => wrong(name, "a function"),
    }
}

fn color(name: &str, value: &Var) -> Result<[f32; 4]> {
    match value {
        Var::Vector(color) => {
            let [r, g, b] = color.to_array();
            Ok([r, g, b, 1.0].map(|part| part.clamp(0.0, 1.0)))
        }
        Var::Text(text) => {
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

fn read(element: &Var, deeper: usize, left: &mut usize) -> Result<Element> {
    *left = left
        .checked_sub(1)
        .ok_or_else(|| problem("there are too many elements"))?;
    let deeper = deeper
        .checked_sub(1)
        .ok_or_else(|| problem("the elements are nested too deeply"))?;
    let none = Default::default();
    let table = match element {
        Var::Table(table) => table,
        _ => &none,
    };
    let Some(Var::Text(kind)) = table.get("kind") else {
        return Err(problem(
            "this is no element. Make one with ui.column, ui.text and so on",
        ));
    };
    let mut style = Style::default();
    let mut columns = 1;
    for (key, value) in table {
        if *value == Var::Nil {
            continue;
        }
        match key.as_str() {
            "kind" | "value" | "clicked" | "changed" | "children" => {}
            "width" => style.width = Some(number(key, value)?.max(0.0)),
            "height" => style.height = Some(number(key, value)?.max(0.0)),
            "gap" => style.gap = Some(number(key, value)?.max(0.0)),
            "padding" => style.padding = Some(number(key, value)?.max(0.0)),
            "radius" => style.radius = Some(number(key, value)?.max(0.0)),
            "size" => style.size = Some(number(key, value)?.clamp(1.0, 500.0)),
            "opacity" => style.opacity = Some(number(key, value)?.clamp(0.0, 1.0)),
            "columns" => columns = number(key, value)?.max(1.0) as usize,
            "color" => style.color = Some(color(key, value)?),
            "background" => style.background = Some(color(key, value)?),
            "disabled" => style.disabled = *value == Var::Bool(true),
            "wrap" => style.wrap = *value == Var::Bool(true),
            "align" => {
                style.align = Some(match place(key, value)? {
                    "left" | "top" => 0.0,
                    "center" => 0.5,
                    "right" | "bottom" => 1.0,
                    other => {
                        let known = ["left", "top", "center", "right", "bottom"];
                        return Err(unknown(other, &known));
                    }
                });
            }
            _ => return Err(unknown(key, &STYLES)),
        }
    }
    let mut children = Vec::new();
    for child in table.get("children").map_or(Ok(&[][..]), Var::list)? {
        match child {
            Var::Table(_) => children.push(read(child, deeper, left)?),
            Var::Bool(false) | Var::Nil => {}
            other => return Err(other.mismatch("an element")),
        }
    }
    let nothing = Var::Nil;
    let value = table.get("value").unwrap_or(&nothing);
    let text = |value: &Var| -> Result<String> {
        let text = match value {
            Var::Text(text) => text.clone(),
            Var::Number(number) => number.to_string(),
            Var::Bool(value) => value.to_string(),
            _ => return wrong("the text", "text"),
        };
        Ok(text.chars().take(LONGEST_TEXT).collect())
    };
    let answer = |name: &str| function(name, table.get(name).unwrap_or(&nothing));
    let kind = match kind.as_str() {
        "column" => Kind::Column,
        "row" => Kind::Row,
        "grid" => Kind::Grid(columns),
        "stack" => Kind::Stack,
        "text" => Kind::Text(text(value)?),
        "bar" => Kind::Bar(number("the value", value)?.clamp(0.0, 1.0)),
        "image" => Kind::Image(text(value)?),
        "space" => {
            let size = number("the size", value)?.max(0.0);
            style.width = style.width.or(Some(size));
            style.height = style.height.or(Some(size));
            Kind::Space
        }
        "button" => {
            let inside = match value {
                Var::Table(_) => read(value, deeper, left)?,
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
            Kind::Button(answer("clicked")?)
        }
        "slider" => Kind::Slider(
            number("the value", value)?.clamp(0.0, 1.0),
            answer("changed")?,
        ),
        other => return Err(unknown(other, &KINDS)),
    };
    Ok(Element {
        kind,
        style,
        children,
    })
}
