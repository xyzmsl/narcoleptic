use std::collections::{BTreeMap, BTreeSet, HashMap};

use anyhow::Result;
use glam::{Affine3A, Vec3};
use narcoleptic_ecs::{Entity, Reflect, Registry, Value};
use narcoleptic_scene::{Name, SavedEntity, SavedScene, Transform, read_scene, write_scene};

pub type Id = u64;

const DEEPEST: usize = 256;
const MOST_STEPS: usize = 500;

pub struct Document {
    registry: Registry,
    scene: SavedScene,
    next: Id,
    undo: Vec<Step>,
    redo: Vec<Step>,
    growing: Option<String>,
    saved: Option<usize>,
    changed: BTreeSet<Id>,
    revision: u64,
    selected: Vec<Id>,
}

struct Step {
    name: String,
    selected: Vec<Id>,
    changes: BTreeMap<Id, Change>,
}

#[derive(PartialEq)]
struct Change {
    before: Option<SavedEntity>,
    after: Option<SavedEntity>,
}

pub struct Edit<'a> {
    scene: &'a mut SavedScene,
    next: &'a mut Id,
    before: BTreeMap<Id, Option<SavedEntity>>,
}

impl Document {
    pub fn new(registry: Registry, scene: SavedScene) -> Self {
        Self {
            registry,
            next: scene.keys().next_back().map_or(1, |last| last + 1),
            changed: scene.keys().copied().collect(),
            scene,
            undo: Vec::new(),
            redo: Vec::new(),
            growing: None,
            saved: Some(0),
            revision: 0,
            selected: Vec::new(),
        }
    }

    pub fn read(registry: Registry, text: &str) -> Result<Self> {
        let scene = read_scene(text, &registry)?;
        Ok(Self::new(registry, scene))
    }

    pub fn write(&self) -> Result<String> {
        write_scene(&self.scene, &self.registry)
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    pub fn scene(&self) -> &SavedScene {
        &self.scene
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn is_modified(&self) -> bool {
        self.saved != Some(self.undo.len())
    }

    pub fn mark_saved(&mut self) {
        self.seal();
        self.saved = Some(self.undo.len());
    }

    pub fn take_changed(&mut self) -> BTreeSet<Id> {
        std::mem::take(&mut self.changed)
    }

    pub fn remember_selection(&mut self, selected: &[Id]) {
        if self.selected != selected {
            self.selected = selected.to_vec();
        }
    }

    pub fn touch(&mut self, ids: Vec<Id>) {
        self.changed.extend(ids);
    }

    pub fn contains(&self, id: Id) -> bool {
        self.scene.contains_key(&id)
    }

    pub fn component(&self, id: Id, name: &str) -> Option<&Value> {
        self.scene.get(&id)?.get(name)
    }

    pub fn get<T: Reflect>(&self, id: Id, name: &str) -> Option<T> {
        T::from_value(self.component(id, name)?.clone()).ok()
    }

    pub fn name(&self, id: Id) -> String {
        match self.component(id, "Name") {
            Some(Value::String(name)) if !name.trim().is_empty() => name.clone(),
            _ => format!("Entity {id}"),
        }
    }

    pub fn parent(&self, id: Id) -> Option<Id> {
        match self.component(id, "Parent")? {
            Value::Entity(parent) => Some(parent.to_bits()).filter(|&parent| self.contains(parent)),
            _ => None,
        }
    }

    pub fn families(&self) -> HashMap<Option<Id>, Vec<Id>> {
        let mut families: HashMap<Option<Id>, Vec<Id>> = HashMap::new();
        for &id in self.scene.keys() {
            families.entry(self.parent(id)).or_default().push(id);
        }
        families
    }

    pub fn with_children(&self, ids: &[Id]) -> BTreeSet<Id> {
        let families = self.families();
        let mut found = BTreeSet::new();
        let mut pending = ids.to_vec();
        while let Some(id) = pending.pop() {
            if self.contains(id) && found.insert(id) {
                pending.extend(families.get(&Some(id)).into_iter().flatten());
            }
        }
        found
    }

    pub fn topmost(&self, ids: &[Id]) -> Vec<Id> {
        let chosen: BTreeSet<Id> = ids.iter().copied().collect();
        let has_selected_ancestor = |id: Id| {
            let mut next = self.parent(id);
            for _ in 0..DEEPEST {
                let Some(current) = next else { break };
                if chosen.contains(&current) {
                    return true;
                }
                next = self.parent(current);
            }
            false
        };
        let topmost = |&id: &Id| self.contains(id) && !has_selected_ancestor(id);
        ids.iter().copied().filter(topmost).collect()
    }

    pub fn parent_place(&self, id: Id) -> Affine3A {
        let mut place = Affine3A::IDENTITY;
        let mut next = self.parent(id);
        for _ in 0..DEEPEST {
            let Some(current) = next else { break };
            let Some(transform) = self.get::<Transform>(current, "Transform") else {
                break;
            };
            place = transform.to_affine() * place;
            next = self.parent(current);
        }
        place
    }

    pub fn place(&self, id: Id) -> Option<Affine3A> {
        let transform: Transform = self.get(id, "Transform")?;
        Some(self.parent_place(id) * transform.to_affine())
    }

    pub fn change<R>(
        &mut self,
        name: &str,
        key: Option<&str>,
        f: impl FnOnce(&mut Edit) -> R,
    ) -> R {
        let mut edit = Edit {
            scene: &mut self.scene,
            next: &mut self.next,
            before: BTreeMap::new(),
        };
        let result = f(&mut edit);
        let mut changes = BTreeMap::new();
        for (id, before) in edit.before {
            let after = self.scene.get(&id).cloned();
            if before != after {
                self.changed.insert(id);
                changes.insert(id, Change { before, after });
            }
        }
        if changes.is_empty() {
            return result;
        }
        self.revision += 1;
        self.redo.clear();
        if let (Some(_), Some(step)) = (key.filter(|&k| self.growing(k)), self.undo.last_mut()) {
            for (id, change) in changes {
                match step.changes.get_mut(&id) {
                    Some(known) => known.after = change.after,
                    None => {
                        step.changes.insert(id, change);
                    }
                }
            }
            return result;
        }
        self.seal();
        if self.saved.is_some_and(|saved| saved > self.undo.len()) {
            self.saved = None;
        }
        self.undo.push(Step {
            name: name.to_owned(),
            selected: self.selected.clone(),
            changes,
        });
        if self.undo.len() > MOST_STEPS {
            self.undo.remove(0);
            self.saved = self.saved.and_then(|saved| saved.checked_sub(1));
        }
        self.growing = key.map(str::to_owned);
        result
    }

    fn growing(&self, key: &str) -> bool {
        self.growing.as_deref() == Some(key)
    }

    pub fn seal(&mut self) {
        let grew = self.growing.take().is_some();
        let pointless = |step: &Step| {
            let mut changes = step.changes.values();
            changes.all(|change| change.before == change.after)
        };
        if grew && self.undo.last().is_some_and(pointless) {
            self.undo.pop();
        }
    }

    pub fn abandon(&mut self) {
        if self.growing.take().is_some() {
            self.undo();
            self.redo.pop();
        }
    }

    pub fn undo_name(&self) -> Option<&str> {
        self.undo.last().map(|step| step.name.as_str())
    }

    pub fn redo_name(&self) -> Option<&str> {
        self.redo.last().map(|step| step.name.as_str())
    }

    pub fn undo(&mut self) -> Option<Vec<Id>> {
        self.seal();
        let step = self.undo.pop()?;
        for (&id, change) in &step.changes {
            self.restore(id, change.before.clone());
        }
        let selected = step.selected.clone();
        self.redo.push(step);
        Some(selected)
    }

    pub fn redo(&mut self) -> Option<Vec<Id>> {
        self.seal();
        let step = self.redo.pop()?;
        for (&id, change) in &step.changes {
            self.restore(id, change.after.clone());
        }
        let touched = step.changes.keys().copied().collect();
        self.undo.push(step);
        Some(touched)
    }

    fn restore(&mut self, id: Id, entity: Option<SavedEntity>) {
        match entity {
            Some(entity) => self.scene.insert(id, entity),
            None => self.scene.remove(&id),
        };
        self.changed.insert(id);
        self.revision += 1;
    }

    pub fn free_name(&self, wanted: &str) -> String {
        let taken: BTreeSet<String> = self.scene.keys().map(|&id| self.name(id)).collect();
        if !taken.contains(wanted) {
            return wanted.to_owned();
        }
        let base = wanted.trim_end_matches(|c: char| c.is_ascii_digit());
        let base = if base.ends_with(' ') && base.len() < wanted.len() {
            base.trim_end()
        } else {
            wanted
        };
        (2..)
            .map(|number| format!("{base} {number}"))
            .find(|name| !taken.contains(name))
            .unwrap_or_default()
    }

    pub fn fragment(&self, ids: &[Id]) -> SavedScene {
        self.with_children(ids)
            .into_iter()
            .map(|id| (id, self.scene[&id].clone()))
            .collect()
    }

    pub fn insert(&mut self, step: &str, fragment: &SavedScene, offset: Vec3) -> Vec<Id> {
        let roots: Vec<Id> = fragment
            .iter()
            .filter(|(_, entity)| match entity.get("Parent") {
                Some(Value::Entity(parent)) => !fragment.contains_key(&parent.to_bits()),
                _ => true,
            })
            .map(|(&id, _)| id)
            .collect();
        let names: HashMap<Id, String> = roots
            .iter()
            .filter_map(|id| match fragment[id].get("Name") {
                Some(Value::String(name)) => Some((*id, name.clone())),
                _ => None,
            })
            .collect();
        let mut given = Vec::new();
        for id in &roots {
            let Some(name) = names.get(id) else { continue };
            let mut free = self.free_name(name);
            while given.iter().any(|(_, other)| *other == free) {
                free = next_name(&free);
            }
            given.push((*id, free));
        }
        self.change(step, None, |edit| {
            let ids: HashMap<Id, Id> = fragment.keys().map(|&id| (id, edit.reserve())).collect();
            for (id, entity) in fragment {
                let mut entity = entity.clone();
                for value in entity.values_mut() {
                    value.map_entities(&mut |target| {
                        let new = ids.get(&target.to_bits());
                        new.map_or(target, |&id| Entity::from_bits(id))
                    });
                }
                if let Some((_, name)) = given.iter().find(|(other, _)| other == id) {
                    entity.insert("Name", Name::new(name).to_value());
                }
                if roots.contains(id)
                    && let Some(place) = entity.get_mut("Transform")
                    && let Ok(mut transform) = Transform::from_value(place.clone())
                {
                    transform.translation += offset;
                    *place = transform.to_value();
                }
                edit.put(ids[id], Some(entity));
            }
            roots.iter().map(|id| ids[id]).collect()
        })
    }

    pub fn duplicate(&mut self, ids: &[Id]) -> Vec<Id> {
        let fragment = self.fragment(&self.topmost(ids));
        self.insert("Duplicate", &fragment, Vec3::ZERO)
    }

    pub fn delete(&mut self, ids: &[Id]) {
        let gone = self.with_children(ids);
        self.change("Delete", None, |edit| {
            for &id in &gone {
                edit.put(id, None);
            }
            let others: Vec<Id> = edit.scene.keys().copied().collect();
            for id in others {
                let mut entity = edit.scene[&id].clone();
                let mut found = false;
                for value in entity.values_mut() {
                    value.map_entities(&mut |target| {
                        if gone.contains(&target.to_bits()) {
                            found = true;
                            return Entity::NONE;
                        }
                        target
                    });
                }
                if found {
                    edit.put(id, Some(entity));
                }
            }
        });
    }

    pub fn adopt(&mut self, ids: &[Id], parent: Option<Id>) -> bool {
        let ids = self.topmost(ids);
        if parent.is_some_and(|parent| self.with_children(&ids).contains(&parent)) {
            return false;
        }
        let above = match parent {
            Some(parent) => self.place(parent).unwrap_or(Affine3A::IDENTITY),
            None => Affine3A::IDENTITY,
        };
        if above.matrix3.determinant().abs() < 1e-9 {
            return false;
        }
        let places: Vec<_> = ids.iter().map(|&id| self.place(id)).collect();
        self.change("Change parent", None, |edit| {
            for (&id, place) in ids.iter().zip(places) {
                match parent {
                    Some(parent) => {
                        let parent = Value::Entity(Entity::from_bits(parent));
                        edit.set(id, "Parent", parent);
                    }
                    None => edit.remove(id, "Parent"),
                }
                if let Some(place) = place {
                    edit.set(id, "Transform", local(&above, &place).to_value());
                }
            }
        });
        true
    }
}

fn next_name(name: &str) -> String {
    match name.rsplit_once(' ') {
        Some((base, number)) if number.parse::<u32>().is_ok() => {
            format!("{base} {}", number.parse::<u32>().unwrap_or(0) + 1)
        }
        _ => format!("{name} 2"),
    }
}

pub fn local(above: &Affine3A, place: &Affine3A) -> Transform {
    let inside = above.inverse() * *place;
    let (scale, rotation, translation) = inside.to_scale_rotation_translation();
    Transform {
        translation: tidy(translation),
        rotation: rotation.normalize(),
        scale: tidy(scale),
    }
}

pub fn tidy(vector: Vec3) -> Vec3 {
    let rounded = (vector.as_dvec3() * 1e4).round() / 1e4;
    if vector.abs().max_element() < 1e3 {
        rounded.as_vec3() + Vec3::ZERO
    } else {
        vector
    }
}

impl Edit<'_> {
    fn remember(&mut self, id: Id) {
        self.before
            .entry(id)
            .or_insert_with(|| self.scene.get(&id).cloned());
    }

    fn reserve(&mut self) -> Id {
        *self.next += 1;
        *self.next - 1
    }

    fn put(&mut self, id: Id, entity: Option<SavedEntity>) {
        self.remember(id);
        match entity {
            Some(entity) => self.scene.insert(id, entity),
            None => self.scene.remove(&id),
        };
    }

    pub fn create(&mut self, entity: SavedEntity) -> Id {
        let id = self.reserve();
        self.put(id, Some(entity));
        id
    }

    pub fn set(&mut self, id: Id, component: &'static str, value: Value) {
        self.remember(id);
        if let Some(entity) = self.scene.get_mut(&id) {
            entity.insert(component, value);
        }
    }

    pub fn remove(&mut self, id: Id, component: &str) {
        self.remember(id);
        if let Some(entity) = self.scene.get_mut(&id) {
            entity.remove(component);
        }
    }
}
