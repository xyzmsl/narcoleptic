use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt, fs,
    path::Path,
};

use anyhow::{Context, Result, anyhow, bail};
use narcoleptic_ecs::{ComponentInfo, Entity, Registry, ShapedChanges, ShapedSeed, Value, World};
use serde::{
    Deserializer, Serialize, Serializer,
    de::{DeserializeSeed, Error as _, MapAccess, Visitor},
    ser::SerializeMap,
};

const VERSION: u32 = 1;
const NO_ENTITY: u64 = 0;

pub type SavedEntity = BTreeMap<&'static str, Value>;
pub type SavedScene = BTreeMap<u64, SavedEntity>;

pub fn scene_of(world: &World, registry: &Registry) -> SavedScene {
    let ids: HashMap<Entity, u64> = world.entities().zip(1..).collect();
    world
        .entities()
        .map(|entity| {
            let components = registry.iter().filter_map(|info| {
                let mut value = info.get(world, entity)?;
                value.map_entities(&mut |target| {
                    ids.get(&target)
                        .map_or(Entity::NONE, |&id| Entity::from_bits(id))
                });
                Some((info.name, value))
            });
            (ids[&entity], components.collect())
        })
        .collect()
}

pub fn write_scene(scene: &SavedScene, registry: &Registry) -> Result<String> {
    #[derive(Serialize)]
    struct File<'a> {
        version: u32,
        entities: BTreeMap<u64, Written<'a>>,
    }
    let entities = scene
        .iter()
        .map(|(&id, components)| {
            let components = components
                .iter()
                .map(|(name, value)| {
                    let info = registry
                        .get(name)
                        .ok_or_else(|| anyhow!("there is no component called {name}"))?;
                    let mut value = value.clone();
                    value.map_entities(&mut |target| {
                        let known = scene.contains_key(&target.to_bits());
                        Entity::from_bits(if known { target.to_bits() } else { NO_ENTITY })
                    });
                    Ok((info, value, info.default_value()))
                })
                .collect::<Result<_>>()?;
            Ok((id, Written(components)))
        })
        .collect::<Result<_>>()?;
    let file = File {
        version: VERSION,
        entities,
    };
    let style = ron::ser::PrettyConfig::new().new_line("\n").depth_limit(3);
    let mut text = ron::ser::to_string_pretty(&file, style)?;
    text.push('\n');
    Ok(text)
}

pub fn save_scene(world: &World, registry: &Registry) -> Result<String> {
    write_scene(&scene_of(world, registry), registry)
}

pub fn save_scene_text(path: &Path, text: &str) -> Result<()> {
    let partial = path.with_added_extension("tmp");
    fs::write(&partial, text)
        .and_then(|()| fs::rename(&partial, path))
        .with_context(|| format!("could not save {}", path.display()))
}

pub fn save_scene_file(path: &Path, world: &World, registry: &Registry) -> Result<()> {
    save_scene_text(path, &save_scene(world, registry)?)
}

pub fn read_scene(text: &str, registry: &Registry) -> Result<SavedScene> {
    let file = ron::Options::default().from_str_seed(text, FileSeed(registry))?;
    let known: BTreeSet<u64> = file.keys().copied().collect();
    let mut scene = SavedScene::new();
    for (id, components) in file {
        let mut entity = SavedEntity::new();
        for (info, mut value) in components {
            let mut missing = None;
            value.map_entities(&mut |target| match target.to_bits() {
                NO_ENTITY => Entity::NONE,
                id => {
                    if !known.contains(&id) {
                        missing = Some(id);
                    }
                    target
                }
            });
            if let Some(missing) = missing {
                let name = info.name;
                bail!("entity {id}: {name} refers to entity {missing}, which isn't in the file");
            }
            let value = info
                .complete(value)
                .map_err(|error| anyhow!("entity {id}: {error}"))?;
            entity.insert(info.name, value);
        }
        scene.insert(id, entity);
    }
    Ok(scene)
}

pub fn spawn_scene(
    scene: &SavedScene,
    world: &mut World,
    registry: &Registry,
) -> Result<BTreeMap<u64, Entity>> {
    let created: BTreeMap<u64, Entity> = scene.keys().map(|&id| (id, world.spawn(()))).collect();
    let mut fill = || {
        for (id, components) in scene {
            for (name, value) in components {
                let info = registry
                    .get(name)
                    .ok_or_else(|| anyhow!("there is no component called {name}"))?;
                let mut value = value.clone();
                value.map_entities(&mut |target| {
                    let target = created.get(&target.to_bits());
                    target.copied().unwrap_or(Entity::NONE)
                });
                info.insert(world, created[id], value)
                    .map_err(|error| anyhow!("entity {id}: {error}"))?;
            }
        }
        Ok(())
    };
    if let Err(error) = fill() {
        for &entity in created.values() {
            world.despawn(entity);
        }
        return Err(error);
    }
    Ok(created)
}

pub fn load_scene(text: &str, world: &mut World, registry: &Registry) -> Result<Vec<Entity>> {
    let created = spawn_scene(&read_scene(text, registry)?, world, registry)?;
    Ok(created.into_values().collect())
}

pub fn load_scene_file(path: &Path, world: &mut World, registry: &Registry) -> Result<Vec<Entity>> {
    fs::read_to_string(path)
        .map_err(Into::into)
        .and_then(|text| load_scene(&text, world, registry))
        .with_context(|| format!("could not load {}", path.display()))
}

struct Written<'a>(Vec<(&'a ComponentInfo, Value, Value)>);

impl Serialize for Written<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (info, value, default) in &self.0 {
            let changes = ShapedChanges {
                value,
                default,
                shape: info.shape,
            };
            map.serialize_entry(info.name, &changes)?;
        }
        map.end()
    }
}

type LoadedEntity<'r> = Vec<(&'r ComponentInfo, Value)>;

struct FileSeed<'r>(&'r Registry);

impl<'de, 'r> DeserializeSeed<'de> for FileSeed<'r> {
    type Value = BTreeMap<u64, LoadedEntity<'r>>;

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        d.deserialize_struct("File", &["version", "entities"], self)
    }
}

impl<'de, 'r> Visitor<'de> for FileSeed<'r> {
    type Value = BTreeMap<u64, LoadedEntity<'r>>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a scene with a version and entities")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        if map.next_key::<String>()?.as_deref() != Some("version") {
            return Err(A::Error::custom("a scene has to start with its version"));
        }
        let version: u32 = map.next_value()?;
        if version != VERSION {
            return Err(A::Error::custom(format!(
                "this is scene version {version}, but only version {VERSION} is supported"
            )));
        }
        if map.next_key::<String>()?.as_deref() != Some("entities") {
            return Err(A::Error::custom("expected `entities` after the version"));
        }
        let entities = map.next_value_seed(EntitiesSeed(self.0))?;
        match map.next_key::<String>()? {
            Some(name) => Err(A::Error::custom(format!("unknown name `{name}`"))),
            None => Ok(entities),
        }
    }
}

struct EntitiesSeed<'r>(&'r Registry);

impl<'de, 'r> DeserializeSeed<'de> for EntitiesSeed<'r> {
    type Value = BTreeMap<u64, LoadedEntity<'r>>;

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de, 'r> Visitor<'de> for EntitiesSeed<'r> {
    type Value = BTreeMap<u64, LoadedEntity<'r>>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("numbered entities")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut entities = BTreeMap::new();
        while let Some(id) = map.next_key::<u64>()? {
            if id == NO_ENTITY {
                return Err(A::Error::custom("entity numbers start at 1"));
            }
            let components = map.next_value_seed(ComponentsSeed(self.0))?;
            if entities.insert(id, components).is_some() {
                return Err(A::Error::custom(format!("there are two entities {id}")));
            }
        }
        Ok(entities)
    }
}

struct ComponentsSeed<'r>(&'r Registry);

impl<'de, 'r> DeserializeSeed<'de> for ComponentsSeed<'r> {
    type Value = LoadedEntity<'r>;

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de, 'r> Visitor<'de> for ComponentsSeed<'r> {
    type Value = LoadedEntity<'r>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("components by name")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut components: LoadedEntity = Vec::new();
        while let Some(name) = map.next_key::<String>()? {
            let info = self
                .0
                .get(&name)
                .ok_or_else(|| A::Error::custom(format!("there is no component called {name}")))?;
            if components.iter().any(|(other, _)| other.name == info.name) {
                return Err(A::Error::custom(format!("{name} is there twice")));
            }
            components.push((info, map.next_value_seed(ShapedSeed(info.shape))?));
        }
        Ok(components)
    }
}
