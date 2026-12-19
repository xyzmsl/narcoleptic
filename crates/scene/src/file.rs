use std::{
    collections::{BTreeMap, HashMap},
    fmt, fs,
    path::Path,
};

use anyhow::{Context, Result, anyhow, bail};
use narcoleptic_ecs::{ComponentInfo, Entity, Registry, ShapedSeed, ShapedValue, Value, World};
use serde::{
    Deserializer, Serialize, Serializer,
    de::{DeserializeSeed, Error as _, MapAccess, Visitor},
    ser::SerializeMap,
};

const VERSION: u32 = 1;
const NO_ENTITY: u64 = 0;

pub fn save_scene(world: &World, registry: &Registry) -> Result<String> {
    let ids: HashMap<Entity, u64> = world.entities().zip(1..).collect();
    let entities = world
        .entities()
        .map(|entity| {
            let components = registry.iter().filter_map(|info| {
                let mut value = info.get(world, entity)?;
                value.map_entities(&mut |target| {
                    Entity::from_bits(ids.get(&target).copied().unwrap_or(NO_ENTITY))
                });
                Some((info, value))
            });
            (ids[&entity], SavedEntity(components.collect()))
        })
        .collect();

    #[derive(Serialize)]
    struct File<'a> {
        version: u32,
        entities: BTreeMap<u64, SavedEntity<'a>>,
    }
    let file = File {
        version: VERSION,
        entities,
    };
    let style = ron::ser::PrettyConfig::new().new_line("\n").depth_limit(3);
    let mut text = ron::ser::to_string_pretty(&file, style)?;
    text.push('\n');
    Ok(text)
}

pub fn save_scene_file(path: &Path, world: &World, registry: &Registry) -> Result<()> {
    let text = save_scene(world, registry)?;
    let partial = path.with_added_extension("tmp");
    fs::write(&partial, text)
        .and_then(|()| fs::rename(&partial, path))
        .with_context(|| format!("could not save {}", path.display()))
}

pub fn load_scene(text: &str, world: &mut World, registry: &Registry) -> Result<Vec<Entity>> {
    let saved = ron::Options::default().from_str_seed(text, FileSeed(registry))?;
    let created = saved
        .keys()
        .map(|&id| (id, world.spawn(())))
        .collect::<BTreeMap<u64, Entity>>();
    let fill = || {
        for (id, components) in saved {
            for (info, mut value) in components {
                let mut missing = None;
                value.map_entities(&mut |target| match target.to_bits() {
                    NO_ENTITY => Entity::NONE,
                    id => *created.get(&id).unwrap_or_else(|| {
                        missing = Some(id);
                        &Entity::NONE
                    }),
                });
                if let Some(missing) = missing {
                    let name = info.name;
                    bail!(
                        "entity {id}: {name} refers to entity {missing}, which isn't in the file"
                    );
                }
                info.insert(world, created[&id], value)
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
    Ok(created.into_values().collect())
}

pub fn load_scene_file(path: &Path, world: &mut World, registry: &Registry) -> Result<Vec<Entity>> {
    fs::read_to_string(path)
        .map_err(Into::into)
        .and_then(|text| load_scene(&text, world, registry))
        .with_context(|| format!("could not load {}", path.display()))
}

struct SavedEntity<'a>(Vec<(&'a ComponentInfo, Value)>);

impl Serialize for SavedEntity<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (info, value) in &self.0 {
            map.serialize_entry(info.name, &ShapedValue(value, info.shape))?;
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
