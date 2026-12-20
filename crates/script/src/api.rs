use std::rc::Rc;

use glam::{Affine3A, Mat3, Quat, Vec3};
use mlua::{
    Error, Lua, LuaString, MetaMethod, Result, Table, UserData, UserDataMethods, UserDataRef,
    Value as Script, Variadic, Vector,
};
use narcoleptic_ecs::{ComponentInfo, Entity, Shape, Value, World};
use narcoleptic_physics::{Cast, Character, RigidBody};
use narcoleptic_scene::{GlobalTransform, Name, Parent, Scripts, despawn_tree, world_transform};

use crate::{
    convert::{component, from_script, from_vector, rotation, to_script, unknown, vector},
    host::{Host, Message, Side, Sound, View},
    input::InputRef,
    note::Note,
    saves, ui,
};

const MOST_ENTITIES: usize = 100_000;
const MOST_SOUNDS: usize = 64;
const MOST_LINES: usize = 16;
const LONGEST_LINE: usize = 200;
const MOST_MESSAGES: usize = 200;
const LONGEST_NAME: usize = 64;
const LONGEST_MESSAGE: usize = 12 * 1024;
const DEEPEST_FAMILY: usize = 64;
const FURTHEST: f32 = 10_000.0;

const REMOVED: [&str; 6] = [
    "collectgarbage",
    "gcinfo",
    "getfenv",
    "loadstring",
    "newproxy",
    "setfenv",
];

#[derive(Clone, Copy, PartialEq)]
pub struct Handle(pub Entity);

impl UserData for Handle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("exists", |lua, this, ()| {
            Ok(Host::of(lua)?.world.borrow().contains(this.0))
        });
        methods.add_method("position", |lua, this, ()| {
            let host = Host::of(lua)?;
            host.check(this.0)?;
            Ok(vector(place(&host, this.0).translation.into()))
        });
        methods.add_method("rotation", |lua, this, ()| {
            let host = Host::of(lua)?;
            host.check(this.0)?;
            let (_, turn, _) = place(&host, this.0).to_scale_rotation_translation();
            Ok(Rotation(rotation(turn)?))
        });
        methods.add_method("eyes", |lua, this, ()| {
            let host = Host::of(lua)?;
            host.check(this.0)?;
            let world = host.world.borrow();
            let height = world.get::<Character>(this.0);
            let height = height.map_or(0.0, |character| character.eye_height());
            let feet = Vec3::from(place(&host, this.0).translation);
            Ok(vector(feet + Vec3::Y * height))
        });
        methods.add_method("input", |lua, this, ()| {
            let host = Host::of(lua)?;
            if host.side == Side::Client {
                return Err(Error::runtime(
                    "client scripts only know their own input. Use input:held(...) and so on",
                ));
            }
            let known = host.inputs.borrow().contains_key(&this.0);
            Ok(known.then_some(InputRef::Of(this.0)))
        });
        methods.add_method("send", send);
        methods.add_method("destroy", |lua, this, ()| {
            let host = Host::of(lua)?;
            if !host.world.borrow().contains(this.0) {
                return Ok(());
            }
            host.check_change(this.0)?;
            if host.players.borrow().contains(&this.0) {
                return Err(Error::runtime("players can't be destroyed"));
            }
            despawn_tree(&mut host.world.borrow_mut(), this.0);
            Ok(())
        });
        methods.add_meta_method(MetaMethod::Index, |lua, this, name: LuaString| {
            let host = Host::of(lua)?;
            let info = host.component(&name.to_str()?)?;
            host.check(this.0)?;
            let reference = ComponentRef {
                entity: this.0,
                info,
            };
            match info.shape {
                Shape::Map(_) => Ok(Script::UserData(lua.create_userdata(reference)?)),
                Shape::Struct { .. } if info.has(&host.world.borrow(), this.0) => {
                    Ok(Script::UserData(lua.create_userdata(reference)?))
                }
                Shape::Struct { .. } => Ok(Script::Nil),
                shape => {
                    let value = info.get(&host.world.borrow(), this.0);
                    match value {
                        Some(value) => to_script(lua, &host, &value, shape),
                        None => Ok(Script::Nil),
                    }
                }
            }
        });
        methods.add_meta_method(
            MetaMethod::NewIndex,
            |lua, this, (name, value): (LuaString, Script)| {
                let host = Host::of(lua)?;
                let info = host.component(&name.to_str()?)?;
                host.check_change(this.0)?;
                if value.is_nil() {
                    info.remove(&mut host.world.borrow_mut(), this.0);
                    return Ok(());
                }
                let value = component(&value, &host, info.shape)?;
                info.insert(&mut host.world.borrow_mut(), this.0, value)
                    .map_err(Error::runtime)
            },
        );
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: UserDataRef<Self>| {
            Ok(*this == *other)
        });
        methods.add_meta_method(MetaMethod::ToString, |lua, this, ()| {
            let host = Host::of(lua)?;
            let world = host.world.borrow();
            let name = world.get::<Name>(this.0).map(|name| name.0.clone());
            Ok(match name {
                Some(name) => format!("{:?} ({name})", this.0),
                None => format!("{:?}", this.0),
            })
        });
    }
}

#[derive(Clone, Copy)]
pub struct ComponentRef {
    pub entity: Entity,
    pub info: ComponentInfo,
}

impl ComponentRef {
    pub fn read(&self, host: &Host) -> Result<Value> {
        host.check(self.entity)?;
        match self.info.get(&host.world.borrow(), self.entity) {
            Some(value) => Ok(value),
            None if matches!(self.info.shape, Shape::Map(_)) => Ok(Value::Map(Default::default())),
            None => Err(Error::runtime(format!(
                "this entity has no {} any more",
                self.info.name
            ))),
        }
    }
}

impl UserData for ComponentRef {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Index, |lua, this, name: LuaString| {
            let host = Host::of(lua)?;
            let name = name.to_str()?;
            match (this.read(&host)?, this.info.shape) {
                (Value::Map(items), Shape::Map(shape)) => match items.get(&*name) {
                    Some(item) => to_script(lua, &host, item, shape),
                    None => Ok(Script::Nil),
                },
                (Value::Struct(values), Shape::Struct { fields, names, .. }) => {
                    let mut all = values.iter().zip(*fields);
                    let ((_, value), field) = all
                        .find(|(_, field)| field.name == &*name)
                        .ok_or_else(|| unknown(&name, names))?;
                    to_script(lua, &host, value, field.shape)
                }
                _ => Ok(Script::Nil),
            }
        });
        methods.add_meta_method(
            MetaMethod::NewIndex,
            |lua, this, (name, value): (LuaString, Script)| {
                let host = Host::of(lua)?;
                host.check_change(this.entity)?;
                let name = name.to_str()?;
                let new = match (this.read(&host)?, this.info.shape) {
                    (Value::Map(mut items), Shape::Map(shape)) => {
                        if value.is_nil() {
                            items.remove(&*name);
                        } else {
                            items.insert(name.to_owned(), from_script(&value, shape)?);
                        }
                        Value::Map(items)
                    }
                    (_, Shape::Struct { fields, names, .. }) => {
                        let field = fields.iter().find(|field| field.name == &*name);
                        let field = field.ok_or_else(|| unknown(&name, names))?;
                        Value::Struct(vec![(field.name, from_script(&value, field.shape)?)])
                    }
                    _ => return Ok(()),
                };
                let mut world = host.world.borrow_mut();
                if !this
                    .info
                    .patch(&world, this.entity, new.clone())
                    .map_err(Error::runtime)?
                {
                    this.info
                        .insert(&mut world, this.entity, new)
                        .map_err(Error::runtime)?;
                }
                Ok(())
            },
        );
        methods.add_meta_method(MetaMethod::ToString, |lua, this, ()| {
            let value = this.read(&*Host::of(lua)?)?;
            Ok(format!("{}: {value:?}", this.info.name))
        });
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Rotation(pub Quat);

impl UserData for Rotation {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("inverse", |_, this, ()| Ok(Self(this.0.inverse())));
        methods.add_method("forward", |_, this, ()| Ok(vector(this.0 * Vec3::NEG_Z)));
        methods.add_method(
            "blend",
            |_, this, (other, amount): (UserDataRef<Self>, f32)| {
                Ok(Self(this.0.slerp(other.0, amount.clamp(0.0, 1.0))))
            },
        );
        methods.add_meta_method(MetaMethod::Mul, |lua, this, other: Script| match other {
            Script::Vector(other) => Ok(Script::Vector(vector(this.0 * from_vector(other)))),
            Script::UserData(other) if other.is::<Self>() => {
                let turn = rotation(this.0 * other.borrow::<Self>()?.0)?;
                Ok(Script::UserData(lua.create_userdata(Self(turn))?))
            }
            _ => Err(Error::runtime(
                "a rotation can only be multiplied with a vector or another rotation",
            )),
        });
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: UserDataRef<Self>| {
            Ok(*this == *other)
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| {
            let (axis, angle) = this.0.to_axis_angle();
            Ok(format!(
                "{:.1} degrees around {axis:.2}",
                angle.to_degrees()
            ))
        });
    }
}

pub fn valid(value: &Rotation) -> Result<Quat> {
    rotation(value.0)
}

pub fn install(lua: &Lua, host: &Rc<Host>) -> Result<()> {
    lua.set_app_data(host.clone());
    let globals = lua.globals();
    for name in REMOVED {
        globals.raw_set(name, Script::Nil)?;
    }
    lua.load("math.randomseed(1)").exec()?;
    globals.raw_set("print", lua.create_function(print)?)?;
    globals.raw_set(
        "require",
        lua.create_function(|lua, name: String| Host::of(lua)?.require(lua, &name))?,
    )?;
    globals.raw_set("world", world(lua)?)?;
    globals.raw_set("rotation", rotations(lua)?)?;

    let sound = lua.create_table()?;
    sound.raw_set("play", lua.create_function(play_sound)?)?;
    globals.raw_set("sound", sound)?;
    let screen = lua.create_table()?;
    screen.raw_set("show", lua.create_function(show)?)?;
    globals.raw_set("screen", screen)?;
    globals.raw_set("ui", ui::install(lua)?)?;
    globals.raw_set("save", saves::install(lua)?)?;
    globals.raw_set("game", game(lua)?)?;
    globals.raw_set("camera", camera(lua)?)?;
    if host.side == Side::Client {
        globals.raw_set("input", InputRef::Current)?;
    }
    if host.side == Side::Movement {
        let math: Table = globals.raw_get("math")?;
        for name in ["random", "randomseed"] {
            math.raw_set(name, Script::Nil)?;
        }
    }

    let handles = lua.create_table()?;
    let weak = lua.create_table()?;
    weak.raw_set("__mode", "v")?;
    handles.set_metatable(Some(weak))?;
    *host.handles.borrow_mut() = Some(handles);
    lua.sandbox(true)
}

fn world(lua: &Lua) -> Result<Table> {
    let table = lua.create_table()?;
    table.raw_set("spawn", lua.create_function(spawn)?)?;
    table.raw_set(
        "find",
        lua.create_function(|lua, wanted: LuaString| {
            let host = Host::of(lua)?;
            let wanted = wanted.to_str()?;
            let mut found = Entity::NONE;
            host.world.borrow().each::<(&Name,)>(|entity, (name,)| {
                if found == Entity::NONE && name.0 == *wanted {
                    found = entity;
                }
            });
            host.handle(lua, found)
        })?,
    )?;
    table.raw_set(
        "each",
        lua.create_function(|lua, name: LuaString| {
            let host = Host::of(lua)?;
            let info = host.component(&name.to_str()?)?;
            let entities = info.entities(&host.world.borrow());
            list(lua, &host, &entities)
        })?,
    )?;
    table.raw_set(
        "players",
        lua.create_function(|lua, ()| {
            let host = Host::of(lua)?;
            if host.side == Side::Client {
                return Err(Error::runtime(
                    "only server scripts know all players. Use world.player() for your own",
                ));
            }
            not_in_movement(&host)?;
            let players = host.players.borrow().clone();
            list(lua, &host, &players)
        })?,
    )?;
    table.raw_set(
        "player",
        lua.create_function(|lua, ()| {
            let host = Host::of(lua)?;
            if host.side == Side::Server {
                return Err(Error::runtime(
                    "the server has no player of its own. Use world.players() for all of them",
                ));
            }
            not_in_movement(&host)?;
            let player = host.players.borrow().first().copied();
            host.handle(lua, player.unwrap_or(Entity::NONE))
        })?,
    )?;
    table.raw_set(
        "time",
        lua.create_function(|lua, ()| {
            let host = Host::of(lua)?;
            not_in_movement(&host)?;
            Ok(host.time.get())
        })?,
    )?;
    table.raw_set(
        "gravity",
        lua.create_function(|lua, ()| Ok(Host::of(lua)?.gravity.get()))?,
    )?;
    table.raw_set("cast", lua.create_function(cast)?)?;
    table.raw_set("near", lua.create_function(near)?)?;
    Ok(table)
}

fn not_in_movement(host: &Host) -> Result<()> {
    if host.side == Side::Movement {
        return Err(Error::runtime(
            "this is not possible in a movement script, because it runs several times for the \
             same moment",
        ));
    }
    Ok(())
}

fn place(host: &Host, entity: Entity) -> Affine3A {
    let world = host.world.borrow();
    if let Some(alpha) = host.alpha.get()
        && let Some(place) = world.get::<GlobalTransform>(entity)
    {
        return place.at(alpha);
    }
    world_transform(&world, entity)
}

fn send(
    lua: &Lua,
    this: &Handle,
    (name, data, player): (String, Script, Option<UserDataRef<Handle>>),
) -> Result<()> {
    let host = Host::of(lua)?;
    host.check(this.0)?;
    not_in_movement(&host)?;
    if host.created.borrow().contains(&this.0) {
        return Err(Error::runtime(
            "the server doesn't know this entity, because a client script created it",
        ));
    }
    if name.is_empty() || name.len() > LONGEST_NAME {
        return Err(Error::runtime(format!(
            "the name of a message needs 1 to {LONGEST_NAME} letters"
        )));
    }
    if player.is_some() && host.side == Side::Client {
        return Err(Error::runtime("client scripts can only send to the server"));
    }
    let data = Note::from_script(&data)?;
    if data.encode().len() > LONGEST_MESSAGE {
        return Err(Error::runtime("this message is too long"));
    }
    let mut messages = host.messages.borrow_mut();
    if messages.len() >= MOST_MESSAGES {
        return Err(Error::runtime("there are too many messages at once"));
    }
    messages.push(Message {
        entity: this.0,
        name,
        data,
        player: player.map(|player| player.0),
    });
    Ok(())
}

struct Search {
    ignored: Vec<Entity>,
    radius: f32,
    seen_by: Option<Entity>,
}

impl Search {
    fn read(host: &Host, options: Option<Table>) -> Result<Self> {
        let mut search = Self {
            ignored: Vec::new(),
            radius: 0.0,
            seen_by: None,
        };
        if host.side == Side::Movement {
            search.ignored.push(host.mover.get());
        }
        let entity = |value: &Script| match value {
            Script::UserData(data) if data.is::<Handle>() => Ok(data.borrow::<Handle>()?.0),
            _ => Err(Error::runtime("expected an entity or a list of them")),
        };
        for pair in options.iter().flat_map(Table::pairs::<String, Script>) {
            let (key, value) = pair?;
            match (key.as_str(), &value) {
                ("ignore", Script::Table(list)) => {
                    for item in list.sequence_values::<Script>() {
                        search.ignored.push(entity(&item?)?);
                    }
                }
                ("ignore", value) => search.ignored.push(entity(value)?),
                ("seen_by", value) => search.seen_by = Some(entity(value)?),
                ("radius", Script::Number(radius)) if (0.0..=100.0).contains(radius) => {
                    search.radius = *radius as f32;
                }
                ("radius", _) => {
                    return Err(Error::runtime("the radius has to be from 0 to 100"));
                }
                (other, _) => return Err(unknown(other, &["ignore", "radius", "seen_by"])),
            }
        }
        Ok(search)
    }

    fn ignores(&self, world: &World, entity: Entity) -> bool {
        !world.contains(entity)
            || family(world, entity).any(|entity| self.ignored.contains(&entity))
    }
}

fn family(world: &World, entity: Entity) -> impl Iterator<Item = Entity> {
    std::iter::successors(Some(entity), |&entity| {
        world.get::<Parent>(entity).map(|parent| parent.0)
    })
    .take(DEEPEST_FAMILY)
}

fn whole(world: &World, entity: Entity) -> Entity {
    let important = |&entity: &Entity| {
        world.has::<Character>(entity)
            || world.has::<RigidBody>(entity)
            || world.has::<Scripts>(entity)
    };
    family(world, entity).find(important).unwrap_or(entity)
}

fn cast(
    lua: &Lua,
    (from, direction, distance, options): (Vector, Vector, f32, Option<Table>),
) -> Result<Option<Table>> {
    let host = Host::of(lua)?;
    let search = Search::read(&host, options)?;
    let (from, direction) = (from_vector(from), from_vector(direction));
    if !from.is_finite() || !direction.is_finite() || !distance.is_finite() {
        return Err(Error::runtime(
            "the place, direction or distance is not usable",
        ));
    }
    let past = search.seen_by.and_then(|player| host.seen_by(player));
    let physics = host.physics()?;
    let world = host.world.borrow();
    let hit = physics.borrow().cast(&Cast {
        from,
        direction,
        distance: distance.clamp(0.0, FURTHEST),
        radius: search.radius,
        ignored: &|entity| search.ignores(&world, entity),
        past: past.as_ref(),
    });
    let Some(hit) = hit else { return Ok(None) };
    let table = lua.create_table()?;
    table.raw_set("entity", host.handle(lua, whole(&world, hit.entity))?)?;
    table.raw_set("position", vector(hit.position))?;
    table.raw_set("normal", vector(hit.normal))?;
    table.raw_set("distance", hit.distance)?;
    Ok(Some(table))
}

fn near(lua: &Lua, (place, radius, options): (Vector, f32, Option<Table>)) -> Result<Table> {
    let host = Host::of(lua)?;
    let search = Search::read(&host, options)?;
    let place = from_vector(place);
    if !place.is_finite() || !radius.is_finite() {
        return Err(Error::runtime("the place or radius is not usable"));
    }
    let past = search.seen_by.and_then(|player| host.seen_by(player));
    let physics = host.physics()?;
    let world = host.world.borrow();
    let found = physics.borrow().near(
        place,
        radius.clamp(0.0, FURTHEST),
        &|entity| search.ignores(&world, entity),
        past.as_ref(),
    );
    let mut entities: Vec<Entity> = Vec::new();
    for (entity, _) in found {
        let entity = whole(&world, entity);
        if !entities.contains(&entity) {
            entities.push(entity);
        }
    }
    list(lua, &host, &entities)
}

fn game(lua: &Lua) -> Result<Table> {
    let table = lua.create_table()?;
    table.raw_set("memory", lua.create_table()?)?;
    table.raw_set(
        "load",
        lua.create_function(|lua, scene: String| {
            let host = Host::of(lua)?;
            if host.side != Side::Server {
                return Err(Error::runtime("only server scripts can change the level"));
            }
            let there = host.assets.path(&scene).is_ok_and(|path| path.is_file());
            if !there || !scene.ends_with(".scene.ron") {
                return Err(Error::runtime(format!("there is no scene called {scene}")));
            }
            *host.level.borrow_mut() = Some(scene);
            Ok(())
        })?,
    )?;
    table.raw_set(
        "scene",
        lua.create_function(|lua, ()| Ok(Host::of(lua)?.scene.borrow().clone()))?,
    )?;
    table.raw_set(
        "quit",
        lua.create_function(|lua, ()| {
            let host = Host::of(lua)?;
            if host.side != Side::Client {
                return Err(Error::runtime("only client scripts can close the game"));
            }
            host.quits.set(true);
            Ok(())
        })?,
    )?;
    Ok(table)
}

fn camera(lua: &Lua) -> Result<Table> {
    fn client(lua: &Lua) -> Result<Rc<Host>> {
        let host = Host::of(lua)?;
        if host.side == Side::Client {
            Ok(host)
        } else {
            Err(Error::runtime("only client scripts have a camera"))
        }
    }
    let table = lua.create_table()?;
    table.raw_set(
        "set",
        lua.create_function(
            |lua, (position, turn, degrees): (Vector, UserDataRef<Rotation>, Option<f32>)| {
                let host = client(lua)?;
                let position = from_vector(position);
                let fov_y = degrees.map_or(host.view.get().fov_y, f32::to_radians);
                if !position.is_finite() || !(0.01..3.1).contains(&fov_y) {
                    return Err(Error::runtime("the place or angle is not usable"));
                }
                host.new_view.set(Some(View {
                    position,
                    rotation: turn.0,
                    fov_y,
                }));
                Ok(())
            },
        )?,
    )?;
    table.raw_set(
        "position",
        lua.create_function(|lua, ()| Ok(vector(client(lua)?.view.get().position)))?,
    )?;
    table.raw_set(
        "rotation",
        lua.create_function(|lua, ()| Ok(Rotation(client(lua)?.view.get().rotation)))?,
    )?;
    Ok(table)
}

pub fn movement(lua: &Lua) -> Result<Table> {
    let table = lua.create_table()?;
    table.raw_set(
        "walk",
        lua.create_function(|lua, (this, wanted, acceleration): (Table, Vector, f32)| {
            let dt = Host::of(lua)?.dt.get();
            let velocity = from_vector(this.raw_get("velocity")?);
            let flat = velocity.with_y(0.0);
            let change = from_vector(wanted).with_y(0.0) - flat;
            let flat = flat + change.clamp_length_max((acceleration * dt).max(0.0));
            this.raw_set("velocity", vector(flat.with_y(velocity.y)))
        })?,
    )?;
    table.raw_set(
        "fall",
        lua.create_function(|lua, (this, scale): (Table, Option<f32>)| {
            let host = Host::of(lua)?;
            if this.raw_get("grounded")? {
                return Ok(());
            }
            let mut velocity = from_vector(this.raw_get("velocity")?);
            velocity.y -= host.gravity.get() * scale.unwrap_or(1.0) * host.dt.get();
            this.raw_set("velocity", vector(velocity))
        })?,
    )?;
    table.raw_set(
        "jump",
        lua.create_function(|lua, (this, height): (Table, f32)| {
            let gravity = Host::of(lua)?.gravity.get();
            let mut velocity = from_vector(this.raw_get("velocity")?);
            velocity.y = (2.0 * gravity * height.max(0.0)).sqrt();
            this.raw_set("grounded", false)?;
            this.raw_set("velocity", vector(velocity))
        })?,
    )?;
    table.raw_set(
        "turn",
        lua.create_function(
            |lua, (this, direction, speed): (Table, Vector, Option<f32>)| {
                let direction = from_vector(direction).with_y(0.0);
                if direction.length_squared() < 1e-6 {
                    return Ok(());
                }
                let wanted = Quat::from_rotation_y((-direction.x).atan2(-direction.z));
                let turn = match speed {
                    None => wanted,
                    Some(degrees) => {
                        let now: UserDataRef<Rotation> = this.raw_get("rotation")?;
                        let most = degrees.to_radians().max(0.0) * Host::of(lua)?.dt.get();
                        now.0.rotate_towards(wanted, most)
                    }
                };
                this.raw_set("rotation", Rotation(rotation(turn)?))
            },
        )?,
    )?;
    Ok(table)
}

fn list(lua: &Lua, host: &Host, entities: &[Entity]) -> Result<Table> {
    let table = lua.create_table_with_capacity(entities.len(), 0)?;
    for &entity in entities {
        table.raw_push(host.handle(lua, entity)?)?;
    }
    Ok(table)
}

fn spawn(lua: &Lua, components: Table) -> Result<Script> {
    let host = Host::of(lua)?;
    not_in_movement(&host)?;
    let mut values = Vec::new();
    for pair in components.pairs::<String, Script>() {
        let (name, value) = pair?;
        let info = host.component(&name)?;
        let value = component(&value, &host, info.shape)
            .map_err(|error| Error::runtime(format!("{name}: {error}")))?;
        values.push((info, value));
    }
    values.sort_by_key(|(info, _)| info.name);
    if host.world.borrow().len() >= MOST_ENTITIES {
        return Err(Error::runtime(format!(
            "there are already {MOST_ENTITIES} entities"
        )));
    }
    let mut world = host.world.borrow_mut();
    let entity = world.spawn(());
    for (info, value) in values {
        if let Err(error) = info.insert(&mut world, entity, value) {
            world.despawn(entity);
            return Err(Error::runtime(error));
        }
    }
    if host.side == Side::Client {
        host.created.borrow_mut().insert(entity);
    }
    host.handle(lua, entity)
}

fn rotations(lua: &Lua) -> Result<Table> {
    let table = lua.create_table()?;
    table.raw_set("identity", lua.create_userdata(Rotation(Quat::IDENTITY))?)?;
    table.raw_set(
        "around",
        lua.create_function(|_, (axis, degrees): (Vector, f32)| {
            let axis = from_vector(axis).try_normalize();
            let axis = axis.ok_or_else(|| Error::runtime("the axis has no direction"))?;
            let turn = Quat::from_axis_angle(axis, degrees.to_radians());
            Ok(Rotation(rotation(turn)?))
        })?,
    )?;
    table.raw_set(
        "towards",
        lua.create_function(|_, direction: Vector| {
            let direction = from_vector(direction).try_normalize();
            let direction = direction.ok_or_else(|| Error::runtime("this is no direction"))?;
            let up = if direction.y.abs() > 0.999 {
                Vec3::Z
            } else {
                Vec3::Y
            };
            let right = direction.cross(up).normalize();
            let axes = Mat3::from_cols(right, right.cross(direction), -direction);
            Ok(Rotation(rotation(Quat::from_mat3(&axes))?))
        })?,
    )?;
    Ok(table)
}

fn play_sound(lua: &Lua, (file, position, volume): (String, Vector, Option<f32>)) -> Result<()> {
    let host = Host::of(lua)?;
    not_in_movement(&host)?;
    host.assets.path(&file).map_err(Error::external)?;
    let (position, volume) = (from_vector(position), volume.unwrap_or(1.0));
    if !position.is_finite() || !volume.is_finite() {
        return Err(Error::runtime("the position or volume is not usable"));
    }
    let mut sounds = host.sounds.borrow_mut();
    if sounds.len() < MOST_SOUNDS {
        sounds.push(Sound {
            file,
            position,
            volume: volume.clamp(0.0, 1.0),
        });
    }
    Ok(())
}

fn show(lua: &Lua, (key, text): (String, Option<String>)) -> Result<()> {
    let host = Host::of(lua)?;
    if host.side != Side::Client {
        return Err(Error::runtime("only client scripts have a screen"));
    }
    let mut screen = host.screen.borrow_mut();
    match text {
        None => {
            screen.remove(&key);
        }
        Some(_) if screen.len() >= MOST_LINES && !screen.contains_key(&key) => {
            return Err(Error::runtime(format!(
                "there are already {MOST_LINES} lines on the screen"
            )));
        }
        Some(text) => {
            let text = text.chars().take(LONGEST_LINE).collect();
            screen.insert(key, (host.running.borrow().clone(), text));
        }
    }
    Ok(())
}

fn print(lua: &Lua, values: Variadic<Script>) -> Result<()> {
    let text: Vec<String> = values
        .iter()
        .map(|value| value.to_string())
        .collect::<Result<_>>()?;
    let place = lua.inspect_stack(1, |frame| {
        let file = frame.source().short_src.map(|file| file.into_owned());
        let line = frame.current_line().unwrap_or(0);
        format!("{}:{line}", file.unwrap_or_default())
    });
    let place = place.unwrap_or_default();
    log::info!("{place}: {}", text.join(" "));
    Ok(())
}
