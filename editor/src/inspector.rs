use std::{cell::Cell, ops::RangeInclusive};

use glam::{EulerRot, Quat, Vec2, Vec3, Vec4};
use narcoleptic_ecs::{Entity, Shape, Value};
use narcoleptic_runtime::egui::{self, Color32, Id, RichText, Ui};

use crate::{
    document::{Document, Id as EntityId},
    files::Files,
    templates::{self, NOT_ADDABLE},
};

pub enum Ask {
    Edit(String),
    NewScript,
}

pub struct Inspector<'a> {
    pub ask: Cell<Option<Ask>>,
    pub files: &'a Files,
    pub bounds: Option<(Vec3, Vec3)>,
    pub names: &'a [(EntityId, String)],
}

struct Place<'a> {
    component: &'static str,
    field: &'a str,
    model: &'a str,
    id: Id,
}

enum Choices<'a> {
    Given(&'a [String]),
    Owned(Vec<String>),
    None,
}

impl Place<'_> {
    fn inside<'b>(&'b self, field: &'b str) -> Place<'b> {
        Place {
            component: self.component,
            field,
            model: self.model,
            id: self.id.with(field),
        }
    }
}

impl Inspector<'_> {
    pub fn show(&self, ui: &mut Ui, document: &mut Document, id: EntityId) {
        self.name(ui, document, id);
        ui.add_space(4.0);
        let components: Vec<&'static str> = document.scene()[&id]
            .keys()
            .copied()
            .filter(|name| !matches!(*name, "Name" | "Parent"))
            .collect();
        for &name in components
            .iter()
            .filter(|&&name| name == "Transform")
            .chain(components.iter().filter(|&&name| name != "Transform"))
        {
            self.component(ui, document, id, name);
        }
        ui.add_space(8.0);
        self.add_component(ui, document, id);
    }

    fn name(&self, ui: &mut Ui, document: &mut Document, id: EntityId) {
        let mut name = match document.component(id, "Name") {
            Some(Value::String(name)) => name.clone(),
            _ => String::new(),
        };
        let edit = egui::TextEdit::singleline(&mut name)
            .hint_text(document.name(id))
            .desired_width(f32::INFINITY);
        if ui.add(edit).changed() {
            let key = format!("name {id}");
            document.change("Rename", Some(&key), |edit| {
                edit.set(id, "Name", Value::String(name));
            });
        }
    }

    fn component(&self, ui: &mut Ui, document: &mut Document, id: EntityId, name: &'static str) {
        let Some(info) = document.registry().get(name).copied() else {
            return;
        };
        let Some(mut value) = document.component(id, name).cloned() else {
            return;
        };
        let model = match document.component(id, "MeshRenderer") {
            Some(Value::Struct(fields)) => fields.iter().find_map(|field| match field {
                ("file", Value::String(file)) => Some(file.clone()),
                _ => None,
            }),
            _ => None,
        };
        let model = model.unwrap_or_default();
        let place = Place {
            component: name,
            field: "",
            model: &model,
            id: Id::unique((id, name)),
        };
        let mut remove = false;
        let mut changed = false;
        let state = egui::collapsing_header::CollapsingState::load_with_default_open(
            ui.ctx(),
            place.id,
            true,
        );
        state
            .show_header(ui, |ui| {
                ui.label(RichText::new(words(name)).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let button = egui::Button::new("✖").frame(false).small();
                    remove = ui
                        .add(button)
                        .on_hover_text(format!("Remove {}", words(name)))
                        .clicked();
                });
            })
            .body(|ui| {
                changed = match info.shape {
                    Shape::Struct { .. } => self.value(ui, &mut value, info.shape, &place),
                    _ => {
                        ui.horizontal_wrapped(|ui| self.value(ui, &mut value, info.shape, &place))
                            .inner
                    }
                };
                if name == "Collider" && self.bounds.is_some() {
                    let fit = ui.button("Fit to model");
                    if fit.clicked() {
                        value = self.fit(value.clone());
                        changed = true;
                    }
                }
            });
        if remove {
            document.change(&format!("Remove {}", words(name)), None, |edit| {
                edit.remove(id, name);
            });
        } else if changed {
            match info.complete(value) {
                Ok(value) => {
                    let key = format!("{name} {id}");
                    document.change(&format!("Change {}", words(name)), Some(&key), |edit| {
                        edit.set(id, name, value);
                    });
                }
                Err(error) => log::error!("{error}"),
            }
        }
    }

    fn fit(&self, mut collider: Value) -> Value {
        let Value::Struct(fields) = &mut collider else {
            return collider;
        };
        let middle = self
            .bounds
            .map_or(Vec3::ZERO, |(min, max)| (min + max) * 0.5);
        for (name, field) in fields {
            match (*name, &field) {
                ("shape", Value::Enum(variant, _)) => {
                    if let Some(shape) = templates::fitted_shape(variant, self.bounds) {
                        *field = shape;
                    }
                }
                ("offset", _) => *field = Value::Vec3(middle),
                _ => {}
            }
        }
        collider
    }

    fn add_component(&self, ui: &mut Ui, document: &mut Document, id: EntityId) {
        let missing: Vec<_> = document
            .registry()
            .iter()
            .filter(|info| {
                !NOT_ADDABLE.contains(&info.name) && document.component(id, info.name).is_none()
            })
            .copied()
            .collect();
        ui.menu_button("➕ Add component", |ui| {
            for info in missing {
                if !ui.button(words(info.name)).clicked() {
                    continue;
                }
                let value = match info.name {
                    "Collider" => {
                        use narcoleptic_ecs::Reflect;
                        templates::fitted(self.bounds).to_value()
                    }
                    "Usable" => Value::String("Use".to_owned()),
                    _ => info.default_value(),
                };
                document.change(&format!("Add {}", words(info.name)), None, |edit| {
                    edit.set(id, info.name, value);
                });
                ui.close();
            }
        });
    }

    fn value(&self, ui: &mut Ui, value: &mut Value, shape: &Shape, place: &Place) -> bool {
        match (value, shape) {
            (Value::Struct(values), Shape::Struct { fields, .. }) => {
                let mut changed = false;
                egui::Grid::new(place.id.with("fields"))
                    .num_columns(2)
                    .min_col_width(80.0)
                    .show(ui, |ui| {
                        for ((_, value), field) in values.iter_mut().zip(*fields) {
                            ui.label(words(field.name));
                            let inside = place.inside(field.name);
                            ui.vertical(|ui| {
                                changed |= self.value(ui, value, field.shape, &inside);
                            });
                            ui.end_row();
                        }
                    });
                changed
            }
            (Value::Enum(chosen, payload), Shape::Enum { variants, .. }) => {
                let mut changed = false;
                egui::ComboBox::from_id_salt(place.id.with("variant"))
                    .selected_text(words(chosen))
                    .show_ui(ui, |ui| {
                        for variant in *variants {
                            let selected = *chosen == variant.name;
                            if ui.selectable_label(selected, words(variant.name)).clicked()
                                && !selected
                            {
                                let fitted = (place.component == "Collider")
                                    .then(|| templates::fitted_shape(variant.name, self.bounds));
                                let new = match fitted.flatten() {
                                    Some(Value::Enum(_, payload)) => payload,
                                    _ => variant.payload.map(|shape| Box::new(empty(shape))),
                                };
                                *chosen = variant.name;
                                *payload = new;
                                changed = true;
                            }
                        }
                    });
                let shape = variants.iter().find(|variant| variant.name == *chosen);
                if let (Some(payload), Some(shape)) =
                    (payload, shape.and_then(|variant| variant.payload))
                    && !changed
                {
                    changed |= self.value(ui, payload, shape, &place.inside(chosen));
                }
                changed
            }
            (Value::Option(inner), Shape::Option(shape)) => {
                let mut there = inner.is_some();
                let mut changed = ui.checkbox(&mut there, "").changed();
                if changed {
                    *inner = there.then(|| Box::new(empty(shape)));
                }
                if let Some(inner) = inner {
                    changed |= self.value(ui, inner, shape, place);
                }
                changed
            }
            (Value::List(items), Shape::List(shape)) => self.list(ui, items, shape, place),
            (Value::Map(items), Shape::Map(shape)) => {
                let mut changed = false;
                let mut removed = None;
                for (name, item) in items.iter_mut() {
                    ui.horizontal(|ui| {
                        ui.label(name);
                        changed |= self.value(ui, item, shape, &place.inside(name));
                        if ui.small_button("✖").clicked() {
                            removed = Some(name.clone());
                        }
                    });
                }
                if let Some(name) = removed {
                    items.remove(&name);
                    changed = true;
                }
                let draft = place.id.with("draft");
                let mut name: String = ui.data(|data| data.get_temp(draft)).unwrap_or_default();
                ui.horizontal(|ui| {
                    let edit = egui::TextEdit::singleline(&mut name)
                        .hint_text("New name")
                        .desired_width(90.0);
                    let entered = ui.add(edit).lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    let fits = !name.trim().is_empty() && !items.contains_key(name.trim());
                    let add = ui.add_enabled(fits, egui::Button::new("➕").small());
                    if fits && (entered || add.clicked()) {
                        items.insert(name.trim().to_owned(), empty(shape));
                        name.clear();
                        changed = true;
                    }
                });
                ui.data_mut(|data| data.insert_temp(draft, name));
                changed
            }
            (Value::Bool(on), _) => ui.checkbox(on, "").changed(),
            (Value::Int(number), Shape::Int { min, max }) => ui
                .add(egui::DragValue::new(number).range(*min..=*max))
                .changed(),
            (Value::Float(number), Shape::F32) => {
                let mut small = *number as f32;
                let degrees = matches!(place.field, "fov_y");
                if degrees {
                    small = small.to_degrees();
                }
                let range = limits(place, degrees);
                let pace = speed(small);
                let drag = egui::DragValue::new(&mut small)
                    .speed(pace)
                    .range(range)
                    .suffix(unit(place));
                if !ui.add(drag).changed() {
                    return false;
                }
                if degrees {
                    small = small.to_radians();
                }
                *number = f64::from(small);
                true
            }
            (Value::Float(number), _) => {
                let speed = speed(*number as f32);
                ui.add(egui::DragValue::new(number).speed(speed)).changed()
            }
            (Value::String(text), _) => self.text(ui, text, place),
            (Value::Vec2(vector), _) => {
                let mut numbers = vector.to_array();
                let changed = numbers_row(ui, &mut numbers);
                *vector = Vec2::from_array(numbers);
                changed
            }
            (Value::Vec3(vector), _) if place.field == "color" => {
                let mut color = vector.to_array();
                let changed = ui.color_edit_button_rgb(&mut color).changed();
                *vector = Vec3::from_array(color);
                changed
            }
            (Value::Vec3(vector), _) if place.component == "Environment" => {
                let bright = vector.max_element().max(0.0);
                let mut color = if bright > 0.0 {
                    (*vector / bright).to_array()
                } else {
                    [1.0; 3]
                };
                let mut strength = bright;
                let mut changed = false;
                ui.horizontal(|ui| {
                    changed |= ui.color_edit_button_rgb(&mut color).changed();
                    let drag = egui::DragValue::new(&mut strength)
                        .speed(speed(bright))
                        .range(0.0..=100_000.0);
                    changed |= ui.add(drag).changed();
                });
                if changed {
                    *vector = Vec3::from_array(color) * strength;
                }
                changed
            }
            (Value::Vec3(vector), _) => {
                let mut numbers = vector.to_array();
                let changed = numbers_row(ui, &mut numbers);
                *vector = Vec3::from_array(numbers);
                changed
            }
            (Value::Vec4(vector), _) => {
                let mut numbers = vector.to_array();
                let changed = numbers_row(ui, &mut numbers);
                *vector = Vec4::from_array(numbers);
                changed
            }
            (Value::Quat(turn), _) => rotation(ui, turn, place.id),
            (Value::Entity(entity), _) => self.entity(ui, entity, place.id),
            (value, _) => {
                ui.colored_label(Color32::LIGHT_RED, format!("{value:?}"));
                false
            }
        }
    }

    fn list(&self, ui: &mut Ui, items: &mut Vec<Value>, shape: &Shape, place: &Place) -> bool {
        let mut changed = false;
        let mut removed = None;
        for (i, item) in items.iter_mut().enumerate() {
            let name = i.to_string();
            ui.horizontal(|ui| {
                changed |= self.value(ui, item, shape, &place.inside(&name));
                if let ("Scripts", Value::String(file)) = (place.component, &*item)
                    && ui.small_button("Edit").clicked()
                {
                    self.ask.set(Some(Ask::Edit(file.clone())));
                }
                if ui.small_button("✖").clicked() {
                    removed = Some(i);
                }
            });
        }
        if let Some(i) = removed {
            items.remove(i);
            changed = true;
        }
        if place.component == "Scripts" {
            ui.menu_button("➕ Add script", |ui| {
                if ui.button("New script…").clicked() {
                    self.ask.set(Some(Ask::NewScript));
                    ui.close();
                }
                ui.separator();
                for file in &self.files.scripts {
                    let there = items
                        .iter()
                        .any(|item| matches!(item, Value::String(other) if other == file));
                    if !there && ui.button(file).clicked() {
                        items.push(Value::String(file.clone()));
                        changed = true;
                        ui.close();
                    }
                }
            });
        } else if ui.small_button("➕").clicked() {
            items.push(empty(shape));
            changed = true;
        }
        changed
    }

    fn choices(&self, place: &Place) -> Choices<'_> {
        match (place.component, place.field) {
            ("MeshRenderer", "file") => Choices::Given(&self.files.models),
            ("MeshRenderer", "mesh") => Choices::Owned(self.files.meshes(place.model)),
            ("SoundSource" | "Music", "file") => Choices::Given(&self.files.sounds),
            ("Scripts", _) => Choices::Given(&self.files.scripts),
            _ => Choices::None,
        }
    }

    fn text(&self, ui: &mut Ui, text: &mut String, place: &Place) -> bool {
        let choices = self.choices(place);
        let choices: &[String] = match &choices {
            Choices::Given(choices) => choices,
            Choices::Owned(choices) => choices,
            Choices::None => {
                let edit = egui::TextEdit::singleline(text).desired_width(150.0);
                return ui.add(edit).changed();
            }
        };
        let mut changed = false;
        let known = choices.contains(text);
        let shown = match text.as_str() {
            "" => RichText::new("Choose…").weak(),
            _ if known => RichText::new(text.as_str()),
            _ => RichText::new(format!("{text} is missing")).color(Color32::LIGHT_RED),
        };
        egui::ComboBox::from_id_salt(place.id)
            .selected_text(shown)
            .width(150.0)
            .show_ui(ui, |ui| {
                for choice in choices {
                    if ui.selectable_label(choice == text, choice).clicked() && choice != text {
                        text.clone_from(choice);
                        changed = true;
                    }
                }
            });
        changed
    }

    fn entity(&self, ui: &mut Ui, entity: &mut Entity, id: Id) -> bool {
        let name = self.names.iter().find(|(id, _)| *id == entity.to_bits());
        let name = name.map_or("Nothing", |(_, name)| name);
        let mut changed = false;
        egui::ComboBox::from_id_salt(id)
            .selected_text(name)
            .show_ui(ui, |ui| {
                let nothing = std::iter::once((Entity::NONE, "Nothing"));
                let all = self
                    .names
                    .iter()
                    .map(|(id, name)| (Entity::from_bits(*id), name.as_str()));
                for (choice, name) in nothing.chain(all) {
                    changed |= ui.selectable_value(entity, choice, name).changed();
                }
            });
        changed
    }
}

fn rotation(ui: &mut Ui, turn: &mut Quat, id: Id) -> bool {
    let known: Option<(Quat, [f32; 3])> = ui.data(|data| data.get_temp(id));
    let mut angles = match known {
        Some((quat, angles)) if quat == *turn => angles,
        _ => {
            let (y, x, z) = turn.to_euler(EulerRot::YXZ);
            [x, y, z].map(|angle| (angle.to_degrees() * 1e3).round() / 1e3 + 0.0)
        }
    };
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        for angle in &mut angles {
            let drag = egui::DragValue::new(angle).speed(0.5).suffix("°");
            changed |= ui.add(drag).changed();
        }
    });
    if changed {
        let [x, y, z] = angles.map(f32::to_radians);
        *turn = Quat::from_euler(EulerRot::YXZ, y, x, z);
    }
    ui.data_mut(|data| data.insert_temp(id, (*turn, angles)));
    changed
}

fn numbers_row(ui: &mut Ui, numbers: &mut [f32]) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        for number in numbers {
            let speed = speed(*number).min(0.05);
            changed |= ui.add(egui::DragValue::new(number).speed(speed)).changed();
        }
    });
    changed
}

fn speed(number: f32) -> f32 {
    (number.abs() * 0.01).clamp(0.01, 1000.0)
}

fn limits(place: &Place, degrees: bool) -> RangeInclusive<f32> {
    if degrees {
        return 5.0..=170.0;
    }
    match (place.component, place.field) {
        ("SoundSource" | "Music", "volume") => 0.0..=4.0,
        ("Character" | "PointLight" | "Sun" | "SoundSource", _) => 0.0..=f32::MAX,
        ("Collider", _) | ("PlayerCamera", "distance") => 0.0..=f32::MAX,
        ("PlayerCamera", "pitch") => -90.0..=0.0,
        ("PlayerCamera", "yaw") => -360.0..=360.0,
        _ => f32::MIN..=f32::MAX,
    }
}

fn unit(place: &Place) -> &'static str {
    match place.field {
        "fov_y" | "max_slope" | "yaw" | "pitch" => "°",
        "degrees_per_second" => "°/s",
        "walk_speed" | "run_speed" => " m/s",
        "range" | "radius" | "height" | "jump_height" | "step_height" | "Sphere" | "distance" => {
            " m"
        }
        "mass" => " kg",
        "density" => " kg/m³",
        "lux" => " lx",
        "candela" => " cd",
        _ => "",
    }
}

fn empty(shape: &Shape) -> Value {
    match shape {
        Shape::Bool => Value::Bool(false),
        Shape::Int { min, max } => Value::Int(0.clamp(*min, *max)),
        Shape::F32 | Shape::F64 => Value::Float(0.0),
        Shape::String => Value::String(String::new()),
        Shape::Vec2 => Value::Vec2(Vec2::ZERO),
        Shape::Vec3 => Value::Vec3(Vec3::ZERO),
        Shape::Vec4 => Value::Vec4(Vec4::ZERO),
        Shape::Quat => Value::Quat(Quat::IDENTITY),
        Shape::Entity => Value::Entity(Entity::NONE),
        Shape::Option(_) => Value::Option(None),
        Shape::List(_) => Value::List(Vec::new()),
        Shape::Map(_) => Value::Map(Default::default()),
        Shape::Struct { .. } => Value::Struct(Vec::new()),
        Shape::Enum { variants, .. } => Value::Enum(
            variants[0].name,
            variants[0].payload.map(|shape| Box::new(empty(shape))),
        ),
    }
}

pub fn words(name: &str) -> String {
    let mut words = String::new();
    for (i, c) in name.chars().enumerate() {
        if c == '_' {
            words.push(' ');
        } else if i == 0 {
            words.extend(c.to_uppercase());
        } else if c.is_uppercase() {
            words.push(' ');
            words.extend(c.to_lowercase());
        } else {
            words.push(c);
        }
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_readable() {
        assert_eq!(words("degrees_per_second"), "Degrees per second");
        assert_eq!(words("MeshRenderer"), "Mesh renderer");
    }
}
