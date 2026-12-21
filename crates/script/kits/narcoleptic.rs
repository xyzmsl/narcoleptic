#![allow(static_mut_refs)]

mod numbers;
mod parts;

use std::{
    any::Any,
    collections::BTreeMap,
    fmt,
    ops::{Add, AddAssign, Div, Index, Mul, MulAssign, Neg, Sub, SubAssign},
};

use numbers as op;
pub use parts::*;

mod outside {
    #[link(wasm_import_module = "narcoleptic")]
    unsafe extern "C" {
        pub fn call(op: u32, arguments: *const u8, length: usize) -> i64;
        pub fn take(result: *mut u8);
        pub fn failed(text: *const u8, length: usize);
    }
}

#[track_caller]
fn call(op: u32, arguments: &[Value]) -> Value {
    let mut bytes = Vec::with_capacity(64);
    bytes.push(6);
    bytes.extend((arguments.len() as u32).to_le_bytes());
    arguments.iter().for_each(|argument| argument.write(&mut bytes));
    let length = unsafe { outside::call(op, bytes.as_ptr(), bytes.len()) };
    let size = if length < 0 { -length - 1 } else { length } as usize;
    bytes.clear();
    bytes.reserve(size);
    unsafe {
        outside::take(bytes.as_mut_ptr());
        bytes.set_len(size);
    }
    if length < 0 {
        panic!("{}", String::from_utf8_lossy(&bytes));
    }
    Value::read(&mut &bytes[..])
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Vector {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

pub const fn vector(x: f32, y: f32, z: f32) -> Vector {
    Vector { x, y, z }
}

impl Vector {
    pub const ZERO: Self = vector(0.0, 0.0, 0.0);
    pub const ONE: Self = vector(1.0, 1.0, 1.0);
    pub const UP: Self = vector(0.0, 1.0, 0.0);

    pub fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub fn cross(self, other: Self) -> Self {
        vector(
            self.y * other.z - self.z * other.y,
            self.z * other.x - self.x * other.z,
            self.x * other.y - self.y * other.x,
        )
    }

    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    pub fn distance(self, other: Self) -> f32 {
        (self - other).length()
    }

    pub fn normalized(self) -> Self {
        let length = self.length();
        if length > 0.0 { self / length } else { self }
    }

    pub fn lerp(self, other: Self, amount: f32) -> Self {
        self + (other - self) * amount
    }

    pub fn with_x(self, x: f32) -> Self {
        Self { x, ..self }
    }

    pub fn with_y(self, y: f32) -> Self {
        Self { y, ..self }
    }

    pub fn with_z(self, z: f32) -> Self {
        Self { z, ..self }
    }
}

impl Add for Vector {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        vector(self.x + other.x, self.y + other.y, self.z + other.z)
    }
}

impl Sub for Vector {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        vector(self.x - other.x, self.y - other.y, self.z - other.z)
    }
}

impl Mul<f32> for Vector {
    type Output = Self;

    fn mul(self, by: f32) -> Self {
        vector(self.x * by, self.y * by, self.z * by)
    }
}

impl Mul for Vector {
    type Output = Self;

    fn mul(self, by: Self) -> Self {
        vector(self.x * by.x, self.y * by.y, self.z * by.z)
    }
}

impl Mul<Vector> for f32 {
    type Output = Vector;

    fn mul(self, vector: Vector) -> Vector {
        vector * self
    }
}

impl Div<f32> for Vector {
    type Output = Self;

    fn div(self, by: f32) -> Self {
        vector(self.x / by, self.y / by, self.z / by)
    }
}

impl Neg for Vector {
    type Output = Self;

    fn neg(self) -> Self {
        self * -1.0
    }
}

impl AddAssign for Vector {
    fn add_assign(&mut self, other: Self) {
        *self = *self + other;
    }
}

impl SubAssign for Vector {
    fn sub_assign(&mut self, other: Self) {
        *self = *self - other;
    }
}

impl MulAssign<f32> for Vector {
    fn mul_assign(&mut self, by: f32) {
        *self = *self * by;
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rotation {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

impl Default for Rotation {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Rotation {
    pub const IDENTITY: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 1.0,
    };

    #[track_caller]
    pub fn around(axis: Vector, degrees: f32) -> Self {
        call(op::ROTATION_AROUND, &[axis.into(), degrees.into()]).rotation()
    }

    #[track_caller]
    pub fn towards(direction: Vector) -> Self {
        call(op::ROTATION_TOWARDS, &[direction.into()]).rotation()
    }

    pub fn inverse(self) -> Self {
        Self {
            x: -self.x,
            y: -self.y,
            z: -self.z,
            w: self.w,
        }
    }

    pub fn forward(self) -> Vector {
        self * vector(0.0, 0.0, -1.0)
    }

    #[track_caller]
    pub fn blend(self, other: Self, amount: f32) -> Self {
        call(op::TURN_BLEND, &[self.into(), other.into(), amount.into()]).rotation()
    }
}

impl Mul<Vector> for Rotation {
    type Output = Vector;

    #[track_caller]
    fn mul(self, vector: Vector) -> Vector {
        call(op::TURN_APPLY, &[self.into(), vector.into()]).vector()
    }
}

impl Mul for Rotation {
    type Output = Self;

    #[track_caller]
    fn mul(self, other: Self) -> Self {
        call(op::TURN_COMBINE, &[self.into(), other.into()]).rotation()
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub enum Value {
    #[default]
    Nothing,
    Bool(bool),
    Number(f64),
    Text(String),
    Vector(Vector),
    Rotation(Rotation),
    Entity(Entity),
    List(Vec<Value>),
    Table(BTreeMap<String, Value>),
    Function(u32),
}

static NOTHING: Value = Value::Nothing;

impl Value {
    pub fn table<K: Into<String>>(items: impl IntoIterator<Item = (K, Value)>) -> Self {
        let items = items.into_iter();
        Self::Table(items.map(|(name, value)| (name.into(), value)).collect())
    }

    pub fn set(&mut self, name: &str, value: impl Into<Value>) {
        if !matches!(self, Self::Table(_)) {
            *self = Self::Table(BTreeMap::new());
        }
        if let Self::Table(items) = self {
            items.insert(name.to_owned(), value.into());
        }
    }

    pub fn is_nothing(&self) -> bool {
        *self == Self::Nothing
    }

    pub fn is_true(&self) -> bool {
        *self == Self::Bool(true)
    }

    pub fn number(&self) -> f32 {
        self.precise() as f32
    }

    pub fn precise(&self) -> f64 {
        match self {
            Self::Number(number) => *number,
            _ => 0.0,
        }
    }

    pub fn whole(&self) -> i64 {
        self.precise() as i64
    }

    pub fn text(&self) -> &str {
        match self {
            Self::Text(text) => text,
            _ => "",
        }
    }

    pub fn vector(&self) -> Vector {
        match self {
            Self::Vector(vector) => *vector,
            _ => Vector::ZERO,
        }
    }

    pub fn rotation(&self) -> Rotation {
        match self {
            Self::Rotation(rotation) => *rotation,
            _ => Rotation::IDENTITY,
        }
    }

    pub fn entity(&self) -> Option<Entity> {
        match self {
            Self::Entity(entity) => Some(*entity),
            _ => None,
        }
    }

    pub fn list(&self) -> &[Value] {
        match self {
            Self::List(items) => items,
            _ => &[],
        }
    }

    pub fn get(&self, name: &str) -> &Value {
        match self {
            Self::Table(items) => items.get(name).unwrap_or(&NOTHING),
            _ => &NOTHING,
        }
    }

    fn entities(&self) -> Vec<Entity> {
        self.list().iter().filter_map(Value::entity).collect()
    }

    fn write(&self, out: &mut Vec<u8>) {
        fn text(out: &mut Vec<u8>, text: &str) {
            out.extend((text.len() as u32).to_le_bytes());
            out.extend(text.as_bytes());
        }
        match self {
            Self::Nothing => out.push(0),
            Self::Bool(value) => out.extend([1, u8::from(*value)]),
            Self::Number(value) => {
                out.push(2);
                out.extend(value.to_le_bytes());
            }
            Self::Text(value) => {
                out.push(3);
                text(out, value);
            }
            Self::Vector(value) => {
                out.push(4);
                for part in [value.x, value.y, value.z] {
                    out.extend(part.to_le_bytes());
                }
            }
            Self::Entity(value) => {
                out.push(5);
                out.extend(value.0.to_le_bytes());
            }
            Self::List(items) => {
                out.push(6);
                out.extend((items.len() as u32).to_le_bytes());
                items.iter().for_each(|item| item.write(out));
            }
            Self::Table(items) => {
                out.push(7);
                out.extend((items.len() as u32).to_le_bytes());
                for (name, item) in items {
                    text(out, name);
                    item.write(out);
                }
            }
            Self::Rotation(value) => {
                out.push(8);
                for part in [value.x, value.y, value.z, value.w] {
                    out.extend(part.to_le_bytes());
                }
            }
            Self::Function(id) => {
                out.push(9);
                out.extend(id.to_le_bytes());
            }
        }
    }

    fn read(bytes: &mut &[u8]) -> Self {
        fn take<const N: usize>(bytes: &mut &[u8]) -> [u8; N] {
            let (first, rest) = bytes.split_first_chunk::<N>().expect("the engine sends all");
            *bytes = rest;
            *first
        }
        fn text(bytes: &mut &[u8]) -> String {
            let length = u32::from_le_bytes(take(bytes)) as usize;
            let (text, rest) = bytes.split_at(length);
            *bytes = rest;
            String::from_utf8_lossy(text).into_owned()
        }
        fn part(bytes: &mut &[u8]) -> f32 {
            f32::from_le_bytes(take(bytes))
        }
        match take::<1>(bytes)[0] {
            1 => Self::Bool(take::<1>(bytes) != [0]),
            2 => Self::Number(f64::from_le_bytes(take(bytes))),
            3 => Self::Text(text(bytes)),
            4 => Self::Vector(vector(part(bytes), part(bytes), part(bytes))),
            5 => Self::Entity(Entity(u64::from_le_bytes(take(bytes)))),
            6 => {
                let count = u32::from_le_bytes(take(bytes));
                Self::List((0..count).map(|_| Self::read(bytes)).collect())
            }
            7 => {
                let count = u32::from_le_bytes(take(bytes));
                let items = (0..count).map(|_| (text(bytes), Self::read(bytes)));
                Self::Table(items.collect())
            }
            8 => Self::Rotation(Rotation {
                x: part(bytes),
                y: part(bytes),
                z: part(bytes),
                w: part(bytes),
            }),
            _ => Self::Nothing,
        }
    }
}

impl Index<&str> for Value {
    type Output = Value;

    fn index(&self, name: &str) -> &Value {
        self.get(name)
    }
}

impl Index<usize> for Value {
    type Output = Value;

    fn index(&self, place: usize) -> &Value {
        self.list().get(place).unwrap_or(&NOTHING)
    }
}

macro_rules! values {
    ($($type:ty, $value:ident => $made:expr;)*) => {
        $(impl From<$type> for Value {
            fn from($value: $type) -> Self {
                $made
            }
        })*
    };
}

values! {
    (), _nothing => Self::Nothing;
    bool, value => Self::Bool(value);
    f64, value => Self::Number(value);
    f32, value => Self::Number(value.into());
    i32, value => Self::Number(value.into());
    u32, value => Self::Number(value.into());
    i64, value => Self::Number(value as f64);
    usize, value => Self::Number(value as f64);
    &str, value => Self::Text(value.to_owned());
    &String, value => Self::Text(value.clone());
    String, value => Self::Text(value);
    Vector, value => Self::Vector(value);
    Rotation, value => Self::Rotation(value);
    Entity, value => Self::Entity(value);
}

impl<T: Into<Value>> From<Option<T>> for Value {
    fn from(value: Option<T>) -> Self {
        value.map_or(Self::Nothing, Into::into)
    }
}

impl<T: Into<Value>> From<Vec<T>> for Value {
    fn from(items: Vec<T>) -> Self {
        Self::List(items.into_iter().map(Into::into).collect())
    }
}

impl<T: Into<Value>, const N: usize> From<[T; N]> for Value {
    fn from(items: [T; N]) -> Self {
        Self::List(items.into_iter().map(Into::into).collect())
    }
}

pub trait Convert: Sized {
    fn to_value(&self) -> Value;
    fn from_value(value: &Value) -> Option<Self>;
}

macro_rules! convert {
    ($($type:ty, $pattern:pat => $made:expr;)*) => {
        $(impl Convert for $type {
            fn to_value(&self) -> Value {
                self.clone().into()
            }

            fn from_value(value: &Value) -> Option<Self> {
                match value {
                    $pattern => Some($made),
                    _ => None,
                }
            }
        })*
    };
}

convert! {
    bool, Value::Bool(value) => *value;
    f32, Value::Number(value) => *value as f32;
    f64, Value::Number(value) => *value;
    i64, Value::Number(value) => *value as i64;
    String, Value::Text(value) => value.clone();
    Vector, Value::Vector(value) => *value;
    Rotation, Value::Rotation(value) => *value;
    Entity, Value::Entity(value) => *value;
}

impl Convert for Value {
    fn to_value(&self) -> Value {
        self.clone()
    }

    fn from_value(value: &Value) -> Option<Self> {
        Some(value.clone())
    }
}

impl<T: Convert> Convert for Option<T> {
    fn to_value(&self) -> Value {
        self.as_ref().map_or(Value::Nothing, Convert::to_value)
    }

    fn from_value(value: &Value) -> Option<Self> {
        Some(T::from_value(value))
    }
}

impl<T: Convert> Convert for Vec<T> {
    fn to_value(&self) -> Value {
        Value::List(self.iter().map(Convert::to_value).collect())
    }

    fn from_value(value: &Value) -> Option<Self> {
        Some(value.list().iter().filter_map(T::from_value).collect())
    }
}

impl<T: Convert> Convert for BTreeMap<String, T> {
    fn to_value(&self) -> Value {
        let items = self.iter();
        Value::Table(items.map(|(name, item)| (name.clone(), item.to_value())).collect())
    }

    fn from_value(value: &Value) -> Option<Self> {
        let Value::Table(items) = value else {
            return Some(Self::new());
        };
        let items = items.iter();
        Some(items.filter_map(|(name, item)| Some((name.clone(), T::from_value(item)?))).collect())
    }
}

impl<const N: usize> Convert for [f32; N] {
    fn to_value(&self) -> Value {
        (*self).into()
    }

    fn from_value(value: &Value) -> Option<Self> {
        let mut parts = [0.0; N];
        for (part, item) in parts.iter_mut().zip(value.list()) {
            *part = item.number();
        }
        Some(parts)
    }
}

pub trait Part: Convert {
    const NAME: &'static str;
}

pub trait Parts {
    fn add_to(self, items: &mut BTreeMap<String, Value>);
}

impl<T: Part> Parts for T {
    fn add_to(self, items: &mut BTreeMap<String, Value>) {
        items.insert(T::NAME.to_owned(), self.to_value());
    }
}

macro_rules! parts_of_tuples {
    ($($name:ident)*) => {
        impl<$($name: Parts),*> Parts for ($($name,)*) {
            #[allow(non_snake_case, unused_variables)]
            fn add_to(self, items: &mut BTreeMap<String, Value>) {
                let ($($name,)*) = self;
                $($name.add_to(items);)*
            }
        }
    };
}

parts_of_tuples!();
parts_of_tuples!(A);
parts_of_tuples!(A B);
parts_of_tuples!(A B C);
parts_of_tuples!(A B C D);
parts_of_tuples!(A B C D E);
parts_of_tuples!(A B C D E F);
parts_of_tuples!(A B C D E F G);
parts_of_tuples!(A B C D E F G H);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Entity(u64);

impl fmt::Debug for Entity {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        out.write_str(call(op::ENTITY_DESCRIBE, &[(*self).into()]).text())
    }
}

impl fmt::Display for Entity {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        fmt::Debug::fmt(self, out)
    }
}

impl Entity {
    #[track_caller]
    fn ask(self, op: u32) -> Value {
        call(op, &[self.into()])
    }

    pub fn exists(self) -> bool {
        self.ask(op::ENTITY_EXISTS).is_true()
    }

    #[track_caller]
    pub fn position(self) -> Vector {
        self.ask(op::ENTITY_POSITION).vector()
    }

    #[track_caller]
    pub fn rotation(self) -> Rotation {
        self.ask(op::ENTITY_ROTATION).rotation()
    }

    #[track_caller]
    pub fn eyes(self) -> Vector {
        self.ask(op::ENTITY_EYES).vector()
    }

    #[track_caller]
    pub fn input(self) -> Option<Input> {
        let known = self.ask(op::ENTITY_HAS_INPUT).is_true();
        known.then_some(Input(Some(self)))
    }

    #[track_caller]
    pub fn send(self, name: &str, data: impl Into<Value>) {
        call(op::ENTITY_SEND, &[self.into(), name.into(), data.into()]);
    }

    #[track_caller]
    pub fn send_to(self, player: Entity, name: &str, data: impl Into<Value>) {
        let arguments = [self.into(), name.into(), data.into(), player.into()];
        call(op::ENTITY_SEND, &arguments);
    }

    #[track_caller]
    pub fn destroy(self) {
        self.ask(op::ENTITY_DESTROY);
    }

    #[track_caller]
    pub fn get<T: Part>(self) -> Option<T> {
        match call(op::ENTITY_GET, &[self.into(), T::NAME.into()]) {
            Value::Nothing => None,
            value => T::from_value(&value),
        }
    }

    #[track_caller]
    pub fn has<T: Part>(self) -> bool {
        !call(op::ENTITY_GET, &[self.into(), T::NAME.into()]).is_nothing()
    }

    #[track_caller]
    pub fn set<T: Part>(self, part: T) {
        call(op::ENTITY_SET, &[self.into(), T::NAME.into(), part.to_value()]);
    }

    #[track_caller]
    pub fn change<T: Part>(self, change: impl FnOnce(&mut T)) {
        let Some(mut part) = self.get::<T>() else {
            panic!("this entity has no {}", T::NAME);
        };
        change(&mut part);
        self.set(part);
    }

    #[track_caller]
    pub fn remove<T: Part>(self) {
        call(op::ENTITY_SET, &[self.into(), T::NAME.into(), Value::Nothing]);
    }

    #[track_caller]
    pub fn data(self, name: &str) -> Value {
        call(op::FIELD_GET, &[self.into(), "Data".into(), name.into()])
    }

    #[track_caller]
    pub fn set_data(self, name: &str, value: impl Into<Value>) {
        call(op::FIELD_SET, &[self.into(), "Data".into(), name.into(), value.into()]);
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Input(Option<Entity>);

pub fn input() -> Input {
    Input(None)
}

impl Input {
    #[track_caller]
    fn ask(self, op: u32) -> Value {
        call(op, &[self.0.into()])
    }

    #[track_caller]
    pub fn held(self, name: &str) -> bool {
        call(op::INPUT_HELD, &[self.0.into(), name.into()]).is_true()
    }

    #[track_caller]
    pub fn pressed(self, name: &str) -> bool {
        call(op::INPUT_PRESSED, &[self.0.into(), name.into()]).is_true()
    }

    #[track_caller]
    pub fn stick(self, name: &str) -> Vector {
        call(op::INPUT_STICK, &[self.0.into(), name.into()]).vector()
    }

    #[track_caller]
    pub fn direction(self) -> Vector {
        self.ask(op::INPUT_DIRECTION).vector()
    }

    #[track_caller]
    pub fn aim(self) -> Vector {
        self.ask(op::INPUT_AIM).vector()
    }

    #[track_caller]
    pub fn yaw(self) -> f32 {
        self.ask(op::INPUT_YAW).number()
    }

    #[track_caller]
    pub fn pitch(self) -> f32 {
        self.ask(op::INPUT_PITCH).number()
    }

    #[track_caller]
    pub fn set_aim(self, direction: Vector) {
        call(op::INPUT_SET_AIM, &[self.0.into(), direction.into()]);
    }
}

#[derive(Debug, Clone, Default)]
pub struct Search(BTreeMap<String, Value>);

impl Search {
    pub fn all() -> Self {
        Self::default()
    }

    pub fn ignore(mut self, entity: Entity) -> Self {
        let ignored = self.0.entry("ignore".into()).or_insert(Value::List(Vec::new()));
        if let Value::List(items) = ignored {
            items.push(entity.into());
        }
        self
    }

    pub fn radius(mut self, radius: f32) -> Self {
        self.0.insert("radius".into(), radius.into());
        self
    }

    pub fn seen_by(mut self, player: Entity) -> Self {
        self.0.insert("seen_by".into(), player.into());
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    pub entity: Entity,
    pub position: Vector,
    pub normal: Vector,
    pub distance: f32,
}

pub mod world {
    use super::*;

    #[track_caller]
    pub fn spawn(parts: impl Parts) -> Entity {
        let mut items = BTreeMap::new();
        parts.add_to(&mut items);
        let made = call(op::WORLD_SPAWN, &[Value::Table(items)]);
        made.entity().expect("the engine made one")
    }

    #[track_caller]
    pub fn find(name: &str) -> Option<Entity> {
        call(op::WORLD_FIND, &[name.into()]).entity()
    }

    #[track_caller]
    pub fn each<T: Part>() -> Vec<Entity> {
        call(op::WORLD_EACH, &[T::NAME.into()]).entities()
    }

    #[track_caller]
    pub fn players() -> Vec<Entity> {
        call(op::WORLD_PLAYERS, &[]).entities()
    }

    #[track_caller]
    pub fn player() -> Option<Entity> {
        call(op::WORLD_PLAYER, &[]).entity()
    }

    #[track_caller]
    pub fn time() -> f64 {
        call(op::WORLD_TIME, &[]).precise()
    }

    pub fn gravity() -> f32 {
        call(op::WORLD_GRAVITY, &[]).number()
    }

    #[track_caller]
    pub fn cast(from: Vector, direction: Vector, distance: f32, search: Search) -> Option<Hit> {
        let arguments = [
            from.into(),
            direction.into(),
            distance.into(),
            Value::Table(search.0),
        ];
        let hit = call(op::WORLD_CAST, &arguments);
        Some(Hit {
            entity: hit["entity"].entity()?,
            position: hit["position"].vector(),
            normal: hit["normal"].vector(),
            distance: hit["distance"].number(),
        })
    }

    #[track_caller]
    pub fn near(position: Vector, radius: f32, search: Search) -> Vec<Entity> {
        let arguments = [position.into(), radius.into(), Value::Table(search.0)];
        call(op::WORLD_NEAR, &arguments).entities()
    }
}

pub mod sound {
    use super::*;

    #[track_caller]
    pub fn play(file: &str, position: Vector, volume: f32) {
        call(op::SOUND_PLAY, &[file.into(), position.into(), volume.into()]);
    }
}

pub mod screen {
    use super::*;

    #[track_caller]
    pub fn show(key: &str, text: impl fmt::Display) {
        call(op::SCREEN_SHOW, &[key.into(), text.to_string().into()]);
    }

    #[track_caller]
    pub fn hide(key: &str) {
        call(op::SCREEN_SHOW, &[key.into()]);
    }
}

pub mod camera {
    use super::*;

    #[track_caller]
    pub fn set(position: Vector, rotation: Rotation, degrees: Option<f32>) {
        call(op::CAMERA_SET, &[position.into(), rotation.into(), degrees.into()]);
    }

    #[track_caller]
    pub fn position() -> Vector {
        call(op::CAMERA_POSITION, &[]).vector()
    }

    #[track_caller]
    pub fn rotation() -> Rotation {
        call(op::CAMERA_ROTATION, &[]).rotation()
    }
}

pub mod game {
    use super::*;

    #[track_caller]
    pub fn load(scene: &str) {
        call(op::GAME_LOAD, &[scene.into()]);
    }

    pub fn scene() -> String {
        call(op::GAME_SCENE, &[]).text().to_owned()
    }

    #[track_caller]
    pub fn quit() {
        call(op::GAME_QUIT, &[]);
    }

    pub fn recall(name: &str) -> Value {
        call(op::MEMORY_GET, &[name.into()])
    }

    #[track_caller]
    pub fn remember(name: &str, value: impl Into<Value>) {
        call(op::MEMORY_SET, &[name.into(), value.into()]);
    }
}

pub mod save {
    use super::*;

    #[track_caller]
    pub fn write(name: &str, version: u32, data: impl Into<Value>) {
        call(op::SAVE_WRITE, &[name.into(), version.into(), data.into()]);
    }

    #[track_caller]
    pub fn read(name: &str) -> Option<(Value, u32)> {
        let found = call(op::SAVE_READ, &[name.into()]);
        let version = found[1].whole() as u32;
        (!found.is_nothing()).then(|| (found[0].clone(), version))
    }

    #[track_caller]
    pub fn list() -> Vec<String> {
        let names = call(op::SAVE_LIST, &[]);
        names.list().iter().map(|name| name.text().to_owned()).collect()
    }

    #[track_caller]
    pub fn delete(name: &str) {
        call(op::SAVE_DELETE, &[name.into()]);
    }
}

pub mod ui {
    use super::*;

    #[derive(Debug, Clone, Default)]
    pub struct Element(BTreeMap<String, Value>);

    fn element(kind: &str, value: Value) -> Element {
        let items = [("kind".to_owned(), kind.into()), ("value".to_owned(), value)];
        Element(items.into())
    }

    fn container(kind: &str, children: impl IntoIterator<Item = Element>) -> Element {
        let children = children.into_iter().filter(|child| !child.0.is_empty());
        let children = children.map(|child| Value::Table(child.0)).collect();
        element(kind, Value::Nothing).with("children", Value::List(children))
    }

    pub fn column(children: impl IntoIterator<Item = Element>) -> Element {
        container("column", children)
    }

    pub fn row(children: impl IntoIterator<Item = Element>) -> Element {
        container("row", children)
    }

    pub fn grid(columns: u32, children: impl IntoIterator<Item = Element>) -> Element {
        container("grid", children).with("columns", columns)
    }

    pub fn stack(children: impl IntoIterator<Item = Element>) -> Element {
        container("stack", children)
    }

    pub fn nothing() -> Element {
        Element::default()
    }

    pub fn text(text: impl fmt::Display) -> Element {
        element("text", text.to_string().into())
    }

    pub fn bar(value: f32) -> Element {
        element("bar", value.into())
    }

    pub fn image(file: &str) -> Element {
        element("image", file.into())
    }

    pub fn space(size: f32) -> Element {
        element("space", size.into())
    }

    pub fn button<T: Script>(label: &str, clicked: impl Fn(&mut T, Entity) + 'static) -> Element {
        button_with(text(label), clicked)
    }

    pub fn button_with<T: Script>(
        contents: Element,
        clicked: impl Fn(&mut T, Entity) + 'static,
    ) -> Element {
        element("button", Value::Table(contents.0)).with("clicked", remember(clicked))
    }

    pub fn slider<T: Script>(
        value: f32,
        changed: impl Fn(&mut T, Entity, f32) + 'static,
    ) -> Element {
        element("slider", value.into()).with("changed", remember_with(changed))
    }

    impl Element {
        fn with(mut self, name: &str, value: impl Into<Value>) -> Self {
            self.0.insert(name.to_owned(), value.into());
            self
        }

        pub fn width(self, width: f32) -> Self {
            self.with("width", width)
        }

        pub fn height(self, height: f32) -> Self {
            self.with("height", height)
        }

        pub fn gap(self, gap: f32) -> Self {
            self.with("gap", gap)
        }

        pub fn padding(self, padding: f32) -> Self {
            self.with("padding", padding)
        }

        pub fn radius(self, radius: f32) -> Self {
            self.with("radius", radius)
        }

        pub fn size(self, size: f32) -> Self {
            self.with("size", size)
        }

        pub fn opacity(self, opacity: f32) -> Self {
            self.with("opacity", opacity)
        }

        pub fn color(self, color: impl Into<Value>) -> Self {
            self.with("color", color)
        }

        pub fn background(self, color: impl Into<Value>) -> Self {
            self.with("background", color)
        }

        pub fn align(self, side: &str) -> Self {
            self.with("align", side)
        }

        pub fn wrap(self) -> Self {
            self.with("wrap", true)
        }

        pub fn disabled(self, disabled: bool) -> Self {
            self.with("disabled", disabled)
        }
    }

    #[derive(Debug, Clone, Default)]
    pub struct Placement(BTreeMap<String, Value>);

    pub fn at(place: &str) -> Placement {
        Placement::default().with("at", place)
    }

    pub fn over(entity: Entity) -> Placement {
        Placement::default().with("over", entity)
    }

    impl Placement {
        fn with(mut self, name: &str, value: impl Into<Value>) -> Self {
            self.0.insert(name.to_owned(), value.into());
            self
        }

        pub fn offset(self, offset: Vector) -> Self {
            self.with("offset", offset)
        }

        pub fn margin(self, margin: f32) -> Self {
            self.with("margin", margin)
        }

        pub fn dim(self, dim: f32) -> Self {
            self.with("dim", dim)
        }

        pub fn menu(self) -> Self {
            self.with("menu", true)
        }

        pub fn cancelled<T: Script>(self, call: impl Fn(&mut T, Entity) + 'static) -> Self {
            self.with("cancelled", remember(call))
        }
    }

    #[track_caller]
    pub fn show(name: &str, element: Element, placement: Placement) {
        let arguments = [name.into(), Value::Table(element.0), Value::Table(placement.0)];
        call(op::UI_SHOW, &arguments);
    }

    #[track_caller]
    pub fn hide(name: &str) {
        call(op::UI_HIDE, &[name.into()]);
    }
}

pub fn print(text: impl fmt::Display) {
    call(op::PRINT, &[text.to_string().into()]);
}

pub fn random() -> f32 {
    static mut NOW: u64 = 1;
    let mut mixed = unsafe {
        NOW = NOW.wrapping_add(0x9E3779B97F4A7C15);
        NOW
    };
    mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D049BB133111EB);
    ((mixed ^ (mixed >> 31)) >> 40) as f32 / (1 << 24) as f32
}

#[allow(unused_variables)]
pub trait Script: Any {
    fn start(&mut self, me: Entity) {}
    fn tick(&mut self, me: Entity, dt: f32) {}
    fn frame(&mut self, me: Entity, dt: f32) {}
    fn touched(&mut self, me: Entity, other: Entity) {}
    fn left(&mut self, me: Entity, other: Entity) {}
    fn used(&mut self, me: Entity, player: Entity) {}
    fn message(&mut self, me: Entity, name: &str, data: Value, player: Option<Entity>) {}
    fn joined(&mut self, me: Entity, player: Entity) {}
    fn leaving(&mut self, me: Entity, player: Entity) {}
    fn removed(&mut self, me: Entity) {}
}

pub trait Mover {
    fn steer(&mut self, body: &mut Body, input: Input, dt: f32);
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Body {
    pub entity: Entity,
    pub position: Vector,
    pub velocity: Vector,
    pub grounded: bool,
    pub rotation: Rotation,
}

impl Body {
    fn new(entity: Entity) -> Self {
        let mut body = Self {
            entity,
            position: call(op::MOVER_POSITION, &[]).vector(),
            velocity: Vector::ZERO,
            grounded: false,
            rotation: Rotation::IDENTITY,
        };
        body.load();
        body
    }

    fn load(&mut self) {
        self.velocity = call(op::MOVER_VELOCITY, &[]).vector();
        self.grounded = call(op::MOVER_GROUNDED, &[]).is_true();
        self.rotation = call(op::MOVER_ROTATION, &[]).rotation();
    }

    fn store(&self) {
        call(op::MOVER_SET_VELOCITY, &[self.velocity.into()]);
        call(op::MOVER_SET_GROUNDED, &[self.grounded.into()]);
        call(op::MOVER_SET_ROTATION, &[self.rotation.into()]);
    }

    #[track_caller]
    fn act(&mut self, op: u32, arguments: &[Value]) {
        self.store();
        call(op, arguments);
        self.load();
    }

    #[track_caller]
    pub fn walk(&mut self, velocity: Vector, acceleration: f32) {
        self.act(op::MOVER_WALK, &[velocity.into(), acceleration.into()]);
    }

    #[track_caller]
    pub fn fall(&mut self, scale: f32) {
        self.act(op::MOVER_FALL, &[scale.into()]);
    }

    #[track_caller]
    pub fn jump(&mut self, height: f32) {
        self.act(op::MOVER_JUMP, &[height.into()]);
    }

    #[track_caller]
    pub fn turn(&mut self, direction: Vector, degrees_per_second: f32) {
        self.act(op::MOVER_TURN, &[direction.into(), degrees_per_second.into()]);
    }

    #[track_caller]
    pub fn state(&self, name: &str) -> Value {
        call(op::MOVER_STATE, &[name.into()])
    }

    #[track_caller]
    pub fn set_state(&self, name: &str, value: impl Into<Value>) {
        call(op::MOVER_SET_STATE, &[name.into(), value.into()]);
    }
}

struct Class {
    file: &'static str,
    events: u32,
    make: fn() -> Box<dyn Script>,
    steer: Option<fn(&mut Body, Input, f32)>,
}

struct Instance {
    entity: Entity,
    script: Box<dyn Script>,
}

type Answer = Box<dyn Fn(&mut dyn Any, Entity, f32)>;

#[derive(Default)]
struct Inside {
    classes: Vec<Class>,
    instances: BTreeMap<u32, Instance>,
    functions: BTreeMap<u32, (u32, Answer)>,
    current: u32,
    next: u32,
    sent: Vec<u8>,
}

static mut INSIDE: Option<Inside> = None;

fn inside() -> &'static mut Inside {
    unsafe { INSIDE.get_or_insert_default() }
}

fn remember<T: Script>(call: impl Fn(&mut T, Entity) + 'static) -> Value {
    remember_with(move |this: &mut T, me, _| call(this, me))
}

fn remember_with<T: Script>(call: impl Fn(&mut T, Entity, f32) + 'static) -> Value {
    let inside = inside();
    inside.next += 1;
    let answer = move |this: &mut dyn Any, me: Entity, value: f32| {
        let Some(this) = this.downcast_mut::<T>() else {
            panic!("this function belongs to another script");
        };
        call(this, me, value);
    };
    let known = (inside.current, Box::new(answer) as Answer);
    inside.functions.insert(inside.next, known);
    Value::Function(inside.next)
}

#[doc(hidden)]
pub fn add_script<T: Script + Default>(file: &'static str, events: u32) {
    inside().classes.push(Class {
        file,
        events,
        make: || Box::new(T::default()),
        steer: None,
    });
}

#[doc(hidden)]
pub fn add_mover<T: Mover + Default>(file: &'static str, events: u32) {
    struct Nothing;
    impl Script for Nothing {}
    inside().classes.push(Class {
        file,
        events,
        make: || Box::new(Nothing),
        steer: Some(|body, input, dt| T::default().steer(body, input, dt)),
    });
}

#[doc(hidden)]
pub fn begin(add: fn()) {
    std::panic::set_hook(Box::new(|panic| {
        let place = panic.location();
        let place = place.map(|place| format!("{}:{}: ", place.file(), place.line()));
        let text = format!(
            "{}{}",
            place.unwrap_or_default(),
            panic.payload_as_str().unwrap_or("this went wrong")
        );
        unsafe { outside::failed(text.as_ptr(), text.len()) };
    }));
    add();
}

#[unsafe(no_mangle)]
extern "C" fn nl_alloc(length: usize) -> *mut u8 {
    let sent = &mut inside().sent;
    sent.clear();
    sent.reserve(length);
    unsafe { sent.set_len(length) };
    sent.as_mut_ptr()
}

#[unsafe(no_mangle)]
extern "C" fn nl_classes() -> *const u8 {
    let classes = inside().classes.iter();
    let classes = classes.map(|class| Value::from(vec![class.file.into(), Value::from(class.events)]));
    let classes = Value::List(classes.collect());
    let mut bytes = vec![0; 4];
    classes.write(&mut bytes);
    let length = bytes.len() as u32 - 4;
    bytes[..4].copy_from_slice(&length.to_le_bytes());
    Box::leak(bytes.into_boxed_slice()).as_ptr()
}

#[unsafe(no_mangle)]
extern "C" fn nl_event(kind: u32) {
    let bytes = std::mem::take(&mut inside().sent);
    let sent = Value::read(&mut &bytes[..]);
    inside().sent = bytes;
    let id = sent[0].whole() as u32;
    let find = |file: &str| inside().classes.iter().find(|class| class.file == file);
    match kind {
        0 => {
            inside().current = id;
            if let (Some(class), Some(entity)) = (find(sent[1].text()), sent[2].entity()) {
                let script = (class.make)();
                inside().instances.insert(id, Instance { entity, script });
            }
        }
        1 => {
            inside().current = id;
            let Some(Instance { entity, script }) = inside().instances.get_mut(&id) else {
                return;
            };
            let (me, event, value) = (*entity, sent[1].whole(), &sent[2]);
            let other = || value.entity().unwrap_or(me);
            match event {
                0 => script.start(me),
                1 => script.tick(me, value.number()),
                2 => script.frame(me, value.number()),
                3 => script.touched(me, other()),
                4 => script.left(me, other()),
                5 => script.used(me, other()),
                6 => script.message(me, value.text(), sent[3].clone(), sent[4].entity()),
                7 => script.joined(me, other()),
                8 => script.leaving(me, other()),
                10 => script.removed(me),
                _ => {}
            }
        }
        2 => {
            let steer = find(sent[1].text()).and_then(|class| class.steer);
            if let (Some(steer), Some(entity)) = (steer, sent[2].entity()) {
                let mut body = Body::new(entity);
                steer(&mut body, Input(None), sent[3].number());
                body.store();
            }
        }
        3 => {
            let Some((owner, answer)) = inside().functions.get(&id) else {
                return;
            };
            inside().current = *owner;
            if let Some(Instance { entity, script }) = inside().instances.get_mut(owner) {
                let this: &mut dyn Any = &mut **script;
                answer(this, *entity, sent[1].number());
            }
        }
        4 => {
            inside().instances.remove(&id);
            inside().functions.retain(|_, (owner, _)| *owner != id);
        }
        5 => {
            let used: Vec<u32> = sent.list().iter().map(|id| id.whole() as u32).collect();
            inside().functions.retain(|id, _| used.contains(id));
        }
        _ => {}
    }
}

#[unsafe(no_mangle)]
extern "C" fn nl_functions() -> u32 {
    inside().functions.len() as u32
}
