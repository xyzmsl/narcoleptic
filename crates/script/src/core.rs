use std::vec::IntoIter;

use glam::{Affine3A, Mat3, Quat, Vec3};
use narcoleptic_ecs::{ComponentInfo, Entity, Shape, Value, World};
use narcoleptic_physics::{Cast, Character, PlayerIntent, RigidBody, angles};
use narcoleptic_scene::{GlobalTransform, Name, Parent, Scripts, despawn_tree, world_transform};

use crate::{
    host::{Host, Message, Side, Sound, View},
    problem::{Problem, Result, problem, unknown},
    saves, ui,
    var::{Var, rotation},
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
const MOST_MEMORIES: usize = 10_000;
const FASTEST: f32 = 1000.0;
const LARGEST_STATE: usize = 32;

macro_rules! ops {
    ($($op:ident $name:literal),* $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Op {
            $($op),*
        }

        impl Op {
            pub const ALL: &'static [Self] = &[$(Self::$op),*];

            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$op => $name),*
                }
            }
        }
    };
}

ops! {
    Spawn "world.spawn",
    Find "world.find",
    Each "world.each",
    Players "world.players",
    Player "world.player",
    Time "world.time",
    Gravity "world.gravity",
    Cast "world.cast",
    Near "world.near",
    Around "rotation.around",
    Towards "rotation.towards",
    PlaySound "sound.play",
    ShowLine "screen.show",
    ShowPanel "ui.show",
    HidePanel "ui.hide",
    WriteSave "save.write",
    ReadSave "save.read",
    ListSaves "save.list",
    DeleteSave "save.delete",
    LoadScene "game.load",
    Scene "game.scene",
    Quit "game.quit",
    SetCamera "camera.set",
    CameraPosition "camera.position",
    CameraRotation "camera.rotation",
    Recall "memory.get",
    Remember "memory.set",
    Exists "entity.exists",
    Position "entity.position",
    Rotation "entity.rotation",
    Eyes "entity.eyes",
    HasInput "entity.has_input",
    Send "entity.send",
    Destroy "entity.destroy",
    Describe "entity.describe",
    Look "entity.look",
    Get "entity.get",
    Set "entity.set",
    GetField "field.get",
    SetField "field.set",
    Held "input.held",
    Pressed "input.pressed",
    Stick "input.stick",
    Direction "input.direction",
    Aim "input.aim",
    Yaw "input.yaw",
    Pitch "input.pitch",
    SetAim "input.set_aim",
    Turned "turn.apply",
    Combined "turn.combine",
    Inverse "turn.inverse",
    Blend "turn.blend",
    MoverEntity "mover.entity",
    MoverPosition "mover.position",
    MoverVelocity "mover.velocity",
    MoverGrounded "mover.grounded",
    MoverRotation "mover.rotation",
    MoverState "mover.state",
    SetMoverVelocity "mover.set_velocity",
    SetMoverGrounded "mover.set_grounded",
    SetMoverRotation "mover.set_rotation",
    SetMoverState "mover.set_state",
    Walk "mover.walk",
    Fall "mover.fall",
    Jump "mover.jump",
    Turn "mover.turn",
    Sine "math.sin",
    Cosine "math.cos",
    Tangent "math.tan",
    ArcTangent "math.atan2",
    ArcSine "math.asin",
    ArcCosine "math.acos",
    Power "math.pow",
    Exponential "math.exp",
    Logarithm "math.log",
    Print "print",
}

impl Op {
    pub fn find(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|op| op.name() == name)
    }
}

pub struct Arguments(IntoIter<Var>);

impl Arguments {
    fn any(&mut self) -> Var {
        self.0.next().unwrap_or_default()
    }

    fn maybe<T>(&mut self, read: impl FnOnce(&Var) -> Result<T>) -> Result<Option<T>> {
        match self.any() {
            Var::Nil => Ok(None),
            var => read(&var).map(Some),
        }
    }

    fn entity(&mut self) -> Result<Entity> {
        entity(&self.any())
    }

    fn number(&mut self) -> Result<f32> {
        number(&self.any())
    }

    fn double(&mut self) -> Result<f64> {
        double(&self.any())
    }

    fn vector(&mut self) -> Result<Vec3> {
        vector(&self.any())
    }

    fn turn(&mut self) -> Result<Quat> {
        turn(&self.any())
    }

    fn text(&mut self) -> Result<String> {
        match self.any() {
            Var::Text(text) => Ok(text),
            other => Err(other.mismatch("text")),
        }
    }
}

fn entity(var: &Var) -> Result<Entity> {
    match var {
        Var::Entity(entity) => Ok(*entity),
        other => Err(other.mismatch("an entity")),
    }
}

fn double(var: &Var) -> Result<f64> {
    match var {
        Var::Number(number) => Ok(*number),
        other => Err(other.mismatch("a number")),
    }
}

fn number(var: &Var) -> Result<f32> {
    double(var).map(|number| number as f32)
}

fn vector(var: &Var) -> Result<Vec3> {
    match var {
        Var::Vector(vector) => Ok(*vector),
        other => Err(other.mismatch("a vector")),
    }
}

fn turn(var: &Var) -> Result<Quat> {
    match var {
        Var::Rotation(turn) => Ok(*turn),
        other => Err(other.mismatch("a rotation")),
    }
}

impl Host {
    pub fn call(&self, op: Op, arguments: Vec<Var>) -> Result<Var> {
        let mut args = Arguments(arguments.into_iter());
        let args = &mut args;
        Ok(match op {
            Op::Spawn => self.spawn(&args.any())?.into(),
            Op::Find => self.find(&args.text()?).into(),
            Op::Each => {
                let info = self.component(&args.text()?)?;
                info.entities(&self.world.borrow())[..].into()
            }
            Op::Players => {
                if self.side == Side::Client {
                    return Err(problem(
                        "only server scripts know all players. Use world.player() for your own",
                    ));
                }
                self.not_in_movement()?;
                self.players.borrow()[..].into()
            }
            Op::Player => {
                if self.side == Side::Server {
                    return Err(problem(
                        "the server has no player of its own. Use world.players() for all of them",
                    ));
                }
                self.not_in_movement()?;
                self.players.borrow().first().copied().into()
            }
            Op::Time => {
                self.not_in_movement()?;
                self.time.get().into()
            }
            Op::Gravity => self.gravity.get().into(),
            Op::Cast => {
                let (from, direction) = (args.vector()?, args.vector()?);
                self.cast(from, direction, args.number()?, &args.any())?
            }
            Op::Near => {
                let (place, radius) = (args.vector()?, args.number()?);
                self.near(place, radius, &args.any())?
            }
            Op::Around => {
                let axis = args.vector()?.try_normalize();
                let axis = axis.ok_or_else(|| problem("the axis has no direction"))?;
                rotation(Quat::from_axis_angle(axis, args.number()?.to_radians()))?.into()
            }
            Op::Towards => towards(args.vector()?)?.into(),
            Op::PlaySound => {
                let (file, position) = (args.text()?, args.vector()?);
                self.play_sound(file, position, args.maybe(number)?.unwrap_or(1.0))?
                    .into()
            }
            Op::ShowLine => {
                let key = args.text()?;
                let text = args.maybe(|text| match text {
                    Var::Number(number) => Ok(number.to_string()),
                    text => text.text().map(str::to_owned),
                })?;
                self.show_line(key, text)?.into()
            }
            Op::ShowPanel => {
                let (name, element) = (args.text()?, args.any());
                ui::show(self, &name, &element, &args.any())?.into()
            }
            Op::HidePanel => ui::hide(self, &args.text()?)?.into(),
            Op::WriteSave => {
                let (name, version) = (args.text()?, args.double()?);
                saves::write(self, &name, version, &args.any())?.into()
            }
            Op::ReadSave => saves::read(self, &args.text()?)?,
            Op::ListSaves => saves::list(self)?,
            Op::DeleteSave => saves::delete(self, &args.text()?)?.into(),
            Op::LoadScene => self.load_scene(args.text()?)?.into(),
            Op::Scene => self.scene.borrow().clone().into(),
            Op::Quit => {
                if self.side != Side::Client {
                    return Err(problem("only client scripts can close the game"));
                }
                self.quits.set(true);
                Var::Nil
            }
            Op::SetCamera => {
                let (position, turn) = (args.vector()?, args.turn()?);
                self.set_camera(position, turn, args.maybe(number)?)?.into()
            }
            Op::CameraPosition => self.camera()?.position.into(),
            Op::CameraRotation => self.camera()?.rotation.into(),
            Op::Recall => self.recall(&args.text()?),
            Op::Remember => {
                let name = args.text()?;
                self.remember(name, args.any())?.into()
            }
            Op::Exists => self.is_there(args.entity()?).into(),
            Op::Position => self.position(args.entity()?)?.into(),
            Op::Rotation => self.facing(args.entity()?)?.into(),
            Op::Eyes => self.eyes(args.entity()?)?.into(),
            Op::HasInput => self.has_input(args.entity()?)?.into(),
            Op::Send => {
                let (to, name, data) = (args.entity()?, args.text()?, args.any());
                self.send(to, name, &data, args.maybe(entity)?)?.into()
            }
            Op::Destroy => self.destroy(args.entity()?)?.into(),
            Op::Describe => self.describe(args.entity()?).into(),
            Op::Look => {
                let (entity, info) = (args.entity()?, self.component(&args.text()?)?);
                self.check(entity)?;
                match info.shape {
                    Shape::Map(_) => Var::Bool(true),
                    Shape::Struct { .. } => info.has(&self.world.borrow(), entity).into(),
                    _ => Var::List(vec![self.get(entity, info)?]),
                }
            }
            Op::Get => {
                let entity = args.entity()?;
                self.get(entity, self.component(&args.text()?)?)?
            }
            Op::Set => {
                let (entity, info) = (args.entity()?, self.component(&args.text()?)?);
                self.set(entity, info, &args.any())?.into()
            }
            Op::GetField => {
                let (entity, info) = (args.entity()?, self.component(&args.text()?)?);
                self.get_field(entity, info, &args.text()?)?
            }
            Op::SetField => {
                let (entity, info) = (args.entity()?, self.component(&args.text()?)?);
                let name = args.text()?;
                self.set_field(entity, info, &name, &args.any())?.into()
            }
            Op::Held => {
                let who = args.maybe(entity)?;
                self.held(who, &args.text()?)?.into()
            }
            Op::Pressed => {
                let who = args.maybe(entity)?;
                self.pressed(who, &args.text()?)?.into()
            }
            Op::Stick => {
                let who = args.maybe(entity)?;
                self.stick(who, &args.text()?)?.into()
            }
            Op::Direction => {
                let who = args.maybe(entity)?;
                self.intent(who, |intent| Ok(intent.direction().into()))?
            }
            Op::Aim => {
                let who = args.maybe(entity)?;
                self.intent(who, |intent| Ok(intent.aim().into()))?
            }
            Op::Yaw => {
                let who = args.maybe(entity)?;
                self.intent(who, |intent| Ok(intent.input.yaw.to_degrees().into()))?
            }
            Op::Pitch => {
                let who = args.maybe(entity)?;
                self.intent(who, |intent| Ok(intent.input.pitch.to_degrees().into()))?
            }
            Op::SetAim => {
                let who = args.maybe(entity)?;
                self.set_aim(who, args.vector()?)?.into()
            }
            Op::Turned => (args.turn()? * args.vector()?).into(),
            Op::Combined => rotation(args.turn()? * args.turn()?)?.into(),
            Op::Inverse => args.turn()?.inverse().into(),
            Op::Blend => {
                let (from, to) = (args.turn()?, args.turn()?);
                from.slerp(to, args.number()?.clamp(0.0, 1.0)).into()
            }
            Op::MoverEntity => {
                self.in_movement()?;
                self.mover.get().into()
            }
            Op::MoverPosition => {
                self.in_movement()?;
                self.body.borrow().feet.into()
            }
            Op::MoverVelocity => {
                self.in_movement()?;
                self.body.borrow().motion.velocity.into()
            }
            Op::MoverGrounded => {
                self.in_movement()?;
                self.body.borrow().motion.grounded.into()
            }
            Op::MoverRotation => {
                self.in_movement()?;
                self.body.borrow().rotation.into()
            }
            Op::MoverState => {
                self.in_movement()?;
                let body = self.body.borrow();
                body.state.get(&args.text()?).map(Var::from).into()
            }
            Op::SetMoverVelocity => {
                self.in_movement()?;
                self.body.borrow_mut().motion.velocity = args.vector()?;
                Var::Nil
            }
            Op::SetMoverGrounded => {
                self.in_movement()?;
                self.body.borrow_mut().motion.grounded = args.any() == Var::Bool(true);
                Var::Nil
            }
            Op::SetMoverRotation => {
                self.in_movement()?;
                self.body.borrow_mut().rotation = args.turn()?;
                Var::Nil
            }
            Op::SetMoverState => {
                self.in_movement()?;
                let name = args.text()?;
                let mut body = self.body.borrow_mut();
                match args.any() {
                    Var::Nil => {
                        body.state.remove(&name);
                    }
                    value => {
                        let value = value.to_datum(&name)?;
                        body.state.insert(name, value);
                    }
                }
                Var::Nil
            }
            Op::Walk => {
                self.in_movement()?;
                let (wanted, acceleration) = (args.vector()?, args.number()?);
                let motion = &mut self.body.borrow_mut().motion;
                motion.velocity = self.walk(motion.velocity, wanted, acceleration);
                Var::Nil
            }
            Op::Fall => {
                self.in_movement()?;
                let scale = args.maybe(number)?;
                let motion = &mut self.body.borrow_mut().motion;
                motion.velocity = self.fall(motion.velocity, motion.grounded, scale);
                Var::Nil
            }
            Op::Jump => {
                self.in_movement()?;
                let height = args.number()?;
                let motion = &mut self.body.borrow_mut().motion;
                motion.velocity.y = self.jump(height);
                motion.grounded = false;
                Var::Nil
            }
            Op::Turn => {
                self.in_movement()?;
                let (direction, speed) = (args.vector()?, args.maybe(number)?);
                let body = &mut *self.body.borrow_mut();
                body.rotation = self.turn(body.rotation, direction, speed)?;
                Var::Nil
            }
            Op::Sine => args.double()?.sin().into(),
            Op::Cosine => args.double()?.cos().into(),
            Op::Tangent => args.double()?.tan().into(),
            Op::ArcTangent => args.double()?.atan2(args.double()?).into(),
            Op::ArcSine => args.double()?.asin().into(),
            Op::ArcCosine => args.double()?.acos().into(),
            Op::Power => args.double()?.powf(args.double()?).into(),
            Op::Exponential => args.double()?.exp().into(),
            Op::Logarithm => args.double()?.ln().into(),
            Op::Print => {
                let text = args.text()?;
                match &*self.running.borrow() {
                    Some((_, file)) => log::info!("{file}: {text}"),
                    None => log::info!("{text}"),
                }
                Var::Nil
            }
        })
    }

    pub fn not_in_movement(&self) -> Result<()> {
        if self.side == Side::Movement {
            return Err(problem(
                "this is not possible in a movement script, because it runs several times for the \
                 same moment",
            ));
        }
        Ok(())
    }

    fn in_movement(&self) -> Result<()> {
        if self.side == Side::Movement {
            Ok(())
        } else {
            Err(problem("only movement scripts can do this"))
        }
    }

    fn place(&self, entity: Entity) -> Result<Affine3A> {
        self.check(entity)?;
        let world = self.world.borrow();
        if let Some(alpha) = self.alpha.get()
            && let Some(place) = world.get::<GlobalTransform>(entity)
        {
            return Ok(place.at(alpha));
        }
        Ok(world_transform(&world, entity))
    }

    pub fn position(&self, entity: Entity) -> Result<Vec3> {
        Ok(self.place(entity)?.translation.into())
    }

    pub fn facing(&self, entity: Entity) -> Result<Quat> {
        let (_, turn, _) = self.place(entity)?.to_scale_rotation_translation();
        rotation(turn)
    }

    pub fn eyes(&self, entity: Entity) -> Result<Vec3> {
        let feet = self.position(entity)?;
        let world = self.world.borrow();
        let height = world.get::<Character>(entity);
        let height = height.map_or(0.0, |character| character.eye_height());
        Ok(feet + Vec3::Y * height)
    }

    pub fn has_input(&self, entity: Entity) -> Result<bool> {
        if self.side == Side::Client {
            return Err(problem(
                "client scripts only know their own input. Use input:held(...) and so on",
            ));
        }
        Ok(self.inputs.borrow().contains_key(&entity))
    }

    pub fn describe(&self, entity: Entity) -> String {
        let world = self.world.borrow();
        let name = world.get::<Name>(entity).map(|name| name.0.clone());
        match name {
            Some(name) => format!("{entity:?} ({name})"),
            None => format!("{entity:?}"),
        }
    }

    pub fn destroy(&self, entity: Entity) -> Result<()> {
        if !self.is_there(entity) {
            return Ok(());
        }
        self.check_change(entity)?;
        if self.players.borrow().contains(&entity) {
            return Err(problem("players can't be destroyed"));
        }
        despawn_tree(&mut self.world.borrow_mut(), entity);
        Ok(())
    }

    pub fn send(&self, to: Entity, name: String, data: &Var, player: Option<Entity>) -> Result<()> {
        self.check(to)?;
        self.not_in_movement()?;
        if self.created.borrow().contains(&to) {
            return Err(problem(
                "the server doesn't know this entity, because a client script created it",
            ));
        }
        if name.is_empty() || name.len() > LONGEST_NAME {
            return Err(problem(format!(
                "the name of a message needs 1 to {LONGEST_NAME} letters"
            )));
        }
        if player.is_some() && self.side == Side::Client {
            return Err(problem("client scripts can only send to the server"));
        }
        let data = data.to_note()?;
        if data.is_too_deep() {
            return Err(problem("these tables are nested too deeply"));
        }
        if data.encode().len() > LONGEST_MESSAGE {
            return Err(problem("this message is too long"));
        }
        let mut messages = self.messages.borrow_mut();
        if messages.len() >= MOST_MESSAGES {
            return Err(problem("there are too many messages at once"));
        }
        messages.push(Message {
            entity: to,
            name,
            data,
            player,
        });
        Ok(())
    }

    fn read(&self, entity: Entity, info: ComponentInfo) -> Result<Value> {
        self.check(entity)?;
        match info.get(&self.world.borrow(), entity) {
            Some(value) => Ok(value),
            None if matches!(info.shape, Shape::Map(_)) => Ok(Value::Map(Default::default())),
            None => Err(problem(format!(
                "this entity has no {} any more",
                info.name
            ))),
        }
    }

    pub fn get(&self, entity: Entity, info: ComponentInfo) -> Result<Var> {
        self.check(entity)?;
        match info.get(&self.world.borrow(), entity) {
            Some(value) => Var::from_value(&value, info.shape),
            None => Ok(Var::Nil),
        }
    }

    pub fn set(&self, entity: Entity, info: ComponentInfo, value: &Var) -> Result<()> {
        self.check_change(entity)?;
        if *value == Var::Nil {
            info.remove(&mut self.world.borrow_mut(), entity);
            return Ok(());
        }
        let value = value.to_value(info.shape)?;
        info.insert(&mut self.world.borrow_mut(), entity, value)
            .map_err(refused)
    }

    pub fn get_field(&self, entity: Entity, info: ComponentInfo, name: &str) -> Result<Var> {
        match (self.read(entity, info)?, info.shape) {
            (Value::Map(items), Shape::Map(shape)) => match items.get(name) {
                Some(item) => Var::from_value(item, shape),
                None => Ok(Var::Nil),
            },
            (Value::Struct(values), Shape::Struct { fields, names, .. }) => {
                let mut all = values.iter().zip(*fields);
                let ((_, value), field) = all
                    .find(|(_, field)| field.name == name)
                    .ok_or_else(|| unknown(name, names))?;
                Var::from_value(value, field.shape)
            }
            _ => Ok(Var::Nil),
        }
    }

    pub fn set_field(
        &self,
        entity: Entity,
        info: ComponentInfo,
        name: &str,
        value: &Var,
    ) -> Result<()> {
        self.check_change(entity)?;
        let new = match (self.read(entity, info)?, info.shape) {
            (Value::Map(mut items), Shape::Map(shape)) => {
                if *value == Var::Nil {
                    items.remove(name);
                } else {
                    items.insert(name.to_owned(), value.to_value(shape)?);
                }
                Value::Map(items)
            }
            (_, Shape::Struct { fields, names, .. }) => {
                let field = fields.iter().find(|field| field.name == name);
                let field = field.ok_or_else(|| unknown(name, names))?;
                Value::Struct(vec![(field.name, value.to_value(field.shape)?)])
            }
            _ => return Ok(()),
        };
        let mut world = self.world.borrow_mut();
        let changed = info.patch(&world, entity, new.clone());
        if !changed.map_err(refused)? {
            info.insert(&mut world, entity, new).map_err(refused)?;
        }
        Ok(())
    }

    fn spawn(&self, components: &Var) -> Result<Entity> {
        self.not_in_movement()?;
        let mut values = Vec::new();
        for (name, value) in components.table()? {
            if *value == Var::Nil {
                continue;
            }
            let info = self.component(name)?;
            let value = value
                .to_value(info.shape)
                .map_err(|error| problem(format!("{name}: {error}")))?;
            values.push((info, value));
        }
        let mut world = self.world.borrow_mut();
        if world.len() >= MOST_ENTITIES {
            return Err(problem(format!(
                "there are already {MOST_ENTITIES} entities"
            )));
        }
        let entity = world.spawn(());
        for (info, value) in values {
            if let Err(error) = info.insert(&mut world, entity, value) {
                world.despawn(entity);
                return Err(refused(error));
            }
        }
        if self.side == Side::Client {
            self.created.borrow_mut().insert(entity);
        }
        Ok(entity)
    }

    fn find(&self, wanted: &str) -> Entity {
        let mut found = Entity::NONE;
        self.world.borrow().each::<(&Name,)>(|entity, (name,)| {
            if found == Entity::NONE && name.0 == wanted {
                found = entity;
            }
        });
        found
    }

    fn cast(&self, from: Vec3, direction: Vec3, distance: f32, options: &Var) -> Result<Var> {
        let search = Search::read(self, options)?;
        if !from.is_finite() || !direction.is_finite() || !distance.is_finite() {
            return Err(problem("the place, direction or distance is not usable"));
        }
        let past = search.seen_by.and_then(|player| self.seen_by(player));
        let physics = self.physics()?;
        let world = self.world.borrow();
        let hit = physics.borrow().cast(&Cast {
            from,
            direction,
            distance: distance.clamp(0.0, FURTHEST),
            radius: search.radius,
            ignored: &|entity| search.ignores(&world, entity),
            past: past.as_ref(),
        });
        let Some(hit) = hit else {
            return Ok(Var::Nil);
        };
        let table = [
            ("entity".to_owned(), whole(&world, hit.entity).into()),
            ("position".to_owned(), hit.position.into()),
            ("normal".to_owned(), hit.normal.into()),
            ("distance".to_owned(), hit.distance.into()),
        ];
        Ok(Var::Table(table.into()))
    }

    fn near(&self, place: Vec3, radius: f32, options: &Var) -> Result<Var> {
        let search = Search::read(self, options)?;
        if !place.is_finite() || !radius.is_finite() {
            return Err(problem("the place or radius is not usable"));
        }
        let past = search.seen_by.and_then(|player| self.seen_by(player));
        let physics = self.physics()?;
        let world = self.world.borrow();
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
        Ok(entities[..].into())
    }

    fn play_sound(&self, file: String, position: Vec3, volume: f32) -> Result<()> {
        self.not_in_movement()?;
        self.assets
            .path(&file)
            .map_err(|error| problem(error.to_string()))?;
        if !position.is_finite() || !volume.is_finite() {
            return Err(problem("the position or volume is not usable"));
        }
        let mut sounds = self.sounds.borrow_mut();
        if sounds.len() < MOST_SOUNDS {
            sounds.push(Sound {
                file,
                position,
                volume: volume.clamp(0.0, 1.0),
            });
        }
        Ok(())
    }

    fn show_line(&self, key: String, text: Option<String>) -> Result<()> {
        if self.side != Side::Client {
            return Err(problem("only client scripts have a screen"));
        }
        let mut screen = self.screen.borrow_mut();
        match text {
            None => {
                screen.remove(&key);
            }
            Some(_) if screen.len() >= MOST_LINES && !screen.contains_key(&key) => {
                return Err(problem(format!(
                    "there are already {MOST_LINES} lines on the screen"
                )));
            }
            Some(text) => {
                let text = text.chars().take(LONGEST_LINE).collect();
                screen.insert(key, (self.running.borrow().clone(), text));
            }
        }
        Ok(())
    }

    fn load_scene(&self, scene: String) -> Result<()> {
        if self.side != Side::Server {
            return Err(problem("only server scripts can change the level"));
        }
        let there = self.assets.path(&scene).is_ok_and(|path| path.is_file());
        if !there || !scene.ends_with(".scene.ron") {
            return Err(problem(format!("there is no scene called {scene}")));
        }
        *self.level.borrow_mut() = Some(scene);
        Ok(())
    }

    fn camera(&self) -> Result<View> {
        if self.side == Side::Client {
            Ok(self.view.get())
        } else {
            Err(problem("only client scripts have a camera"))
        }
    }

    fn set_camera(&self, position: Vec3, rotation: Quat, degrees: Option<f32>) -> Result<()> {
        let fov_y = degrees.map_or(self.camera()?.fov_y, f32::to_radians);
        if !position.is_finite() || !(0.01..3.1).contains(&fov_y) {
            return Err(problem("the place or angle is not usable"));
        }
        self.new_view.set(Some(View {
            position,
            rotation,
            fov_y,
        }));
        Ok(())
    }

    pub fn recall(&self, name: &str) -> Var {
        match self.memory.borrow().get(name) {
            Some(Var::Entity(entity)) if !self.is_there(*entity) => Var::Nil,
            Some(value) => value.clone(),
            None => Var::Nil,
        }
    }

    pub fn remember(&self, name: String, value: Var) -> Result<()> {
        let mut memory = self.memory.borrow_mut();
        match value {
            Var::Nil => {
                memory.remove(&name);
            }
            Var::Function(_) => return Err(problem("functions can't be remembered")),
            _ if memory.len() >= MOST_MEMORIES && !memory.contains_key(&name) => {
                return Err(problem("this is too much to remember"));
            }
            value => {
                memory.insert(name, value);
            }
        }
        Ok(())
    }

    pub fn intent<T>(
        &self,
        who: Option<Entity>,
        read: impl FnOnce(&PlayerIntent) -> Result<T>,
    ) -> Result<T> {
        match who {
            None if self.side == Side::Server => Err(problem(
                "the server has no input of its own. Use the input of a player",
            )),
            None => read(&self.input.borrow()),
            Some(entity) => match self.inputs.borrow().get(&entity) {
                Some(intent) => read(intent),
                None => Err(problem("this player is gone")),
            },
        }
    }

    pub fn held(&self, who: Option<Entity>, name: &str) -> Result<bool> {
        self.intent(who, |intent| button(intent, name, intent.held(name)))
    }

    pub fn pressed(&self, who: Option<Entity>, name: &str) -> Result<bool> {
        self.intent(who, |intent| button(intent, name, intent.pressed(name)))
    }

    pub fn stick(&self, who: Option<Entity>, name: &str) -> Result<Vec3> {
        self.intent(who, |intent| {
            let stick = intent.stick(name);
            let stick = stick.ok_or_else(|| missing(name, &intent.actions.sticks))?;
            Ok(stick.extend(0.0))
        })
    }

    pub fn set_aim(&self, who: Option<Entity>, direction: Vec3) -> Result<()> {
        if self.side != Side::Client || who.is_some() {
            return Err(problem("only client scripts can change the aim"));
        }
        let found = angles(direction).filter(|(yaw, pitch)| yaw.is_finite() && pitch.is_finite());
        let found = found.ok_or_else(|| problem("this is no direction"))?;
        self.aim.set(Some(found));
        Ok(())
    }

    pub fn walk(&self, velocity: Vec3, wanted: Vec3, acceleration: f32) -> Vec3 {
        let flat = velocity.with_y(0.0);
        let change = wanted.with_y(0.0) - flat;
        let most = (acceleration * self.dt.get()).max(0.0);
        (flat + change.clamp_length_max(most)).with_y(velocity.y)
    }

    pub fn fall(&self, velocity: Vec3, grounded: bool, scale: Option<f32>) -> Vec3 {
        if grounded {
            return velocity;
        }
        velocity - Vec3::Y * self.gravity.get() * scale.unwrap_or(1.0) * self.dt.get()
    }

    pub fn jump(&self, height: f32) -> f32 {
        (2.0 * self.gravity.get() * height.max(0.0)).sqrt()
    }

    pub fn turn(&self, now: Quat, direction: Vec3, speed: Option<f32>) -> Result<Quat> {
        let direction = direction.with_y(0.0);
        if direction.length_squared() < 1e-6 {
            return Ok(now);
        }
        let wanted = Quat::from_rotation_y((-direction.x).atan2(-direction.z));
        rotation(match speed {
            None => wanted,
            Some(degrees) => {
                let most = degrees.to_radians().max(0.0) * self.dt.get();
                now.rotate_towards(wanted, most)
            }
        })
    }

    pub fn finish_steering(&self) -> Result<()> {
        let mut body = self.body.borrow_mut();
        if !body.motion.velocity.is_finite() {
            return Err(problem("self.velocity is not usable"));
        }
        if body.state.len() > LARGEST_STATE {
            return Err(problem(format!(
                "self.state can hold up to {LARGEST_STATE} values"
            )));
        }
        body.motion.velocity = body.motion.velocity.clamp_length_max(FASTEST);
        body.rotation = rotation(body.rotation)?;
        Ok(())
    }
}

fn button(intent: &PlayerIntent, name: &str, state: Option<bool>) -> Result<bool> {
    state.ok_or_else(|| missing(name, &intent.actions.buttons))
}

fn refused(error: impl std::fmt::Display) -> Problem {
    problem(error.to_string())
}

fn missing(name: &str, known: &[String]) -> Problem {
    let known: Vec<&str> = known.iter().map(String::as_str).collect();
    problem(format!(
        "{}. The controls in the project settings define what there is",
        unknown(name, &known)
    ))
}

fn towards(direction: Vec3) -> Result<Quat> {
    let direction = direction.try_normalize();
    let direction = direction.ok_or_else(|| problem("this is no direction"))?;
    let up = if direction.y.abs() > 0.999 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let right = direction.cross(up).normalize();
    let axes = Mat3::from_cols(right, right.cross(direction), -direction);
    rotation(Quat::from_mat3(&axes))
}

struct Search {
    ignored: Vec<Entity>,
    radius: f32,
    seen_by: Option<Entity>,
}

impl Search {
    fn read(host: &Host, options: &Var) -> Result<Self> {
        let mut search = Self {
            ignored: Vec::new(),
            radius: 0.0,
            seen_by: None,
        };
        if host.side == Side::Movement {
            search.ignored.push(host.mover.get());
        }
        if *options == Var::Nil {
            return Ok(search);
        }
        let entity = |value: &Var| match value {
            Var::Entity(entity) => Ok(*entity),
            _ => Err(problem("expected an entity or a list of them")),
        };
        for (key, value) in options.table()? {
            match (key.as_str(), value) {
                (_, Var::Nil) => {}
                ("ignore", Var::List(items)) => {
                    for item in items {
                        search.ignored.push(entity(item)?);
                    }
                }
                ("ignore", Var::Table(items)) if items.is_empty() => {}
                ("ignore", value) => search.ignored.push(entity(value)?),
                ("seen_by", value) => search.seen_by = Some(entity(value)?),
                ("radius", Var::Number(radius)) if (0.0..=100.0).contains(radius) => {
                    search.radius = *radius as f32;
                }
                ("radius", _) => return Err(problem("the radius has to be from 0 to 100")),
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
