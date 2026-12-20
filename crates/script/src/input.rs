use mlua::{Error, Lua, LuaString, Result, UserData, UserDataFields, UserDataMethods, Vector};
use narcoleptic_ecs::Entity;
use narcoleptic_physics::{PlayerIntent, angles};

use crate::{
    convert::{from_vector, unknown, vector},
    host::{Host, Side},
};

#[derive(Clone, Copy)]
pub enum InputRef {
    Current,
    Of(Entity),
}

impl InputRef {
    fn read<T>(
        self,
        lua: &Lua,
        read: impl FnOnce(&PlayerIntent) -> std::result::Result<T, Error>,
    ) -> Result<T> {
        let host = Host::of(lua)?;
        match self {
            Self::Current => read(&host.input.borrow()),
            Self::Of(entity) => match host.inputs.borrow().get(&entity) {
                Some(intent) => read(intent),
                None => Err(Error::runtime("this player is gone")),
            },
        }
    }
}

fn button(intent: &PlayerIntent, name: &str, state: Option<bool>) -> Result<bool> {
    state.ok_or_else(|| missing(name, &intent.actions.buttons))
}

fn missing(name: &str, known: &[String]) -> Error {
    let known: Vec<&str> = known.iter().map(String::as_str).collect();
    let Error::RuntimeError(text) = unknown(name, &known) else {
        return unknown(name, &known);
    };
    Error::runtime(format!(
        "{text}. The controls in the project settings define what there is"
    ))
}

impl UserData for InputRef {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("yaw", |lua, this| {
            this.read(lua, |intent| Ok(intent.input.yaw.to_degrees()))
        });
        fields.add_field_method_get("pitch", |lua, this| {
            this.read(lua, |intent| Ok(intent.input.pitch.to_degrees()))
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("held", |lua, this, name: LuaString| {
            let name = name.to_str()?;
            this.read(lua, |intent| button(intent, &name, intent.held(&name)))
        });
        methods.add_method("pressed", |lua, this, name: LuaString| {
            let name = name.to_str()?;
            this.read(lua, |intent| button(intent, &name, intent.pressed(&name)))
        });
        methods.add_method("stick", |lua, this, name: LuaString| {
            let name = name.to_str()?;
            this.read(lua, |intent| {
                let stick = intent.stick(&name);
                let stick = stick.ok_or_else(|| missing(&name, &intent.actions.sticks))?;
                Ok(Vector::new(stick.x, stick.y, 0.0))
            })
        });
        methods.add_method("direction", |lua, this, ()| {
            this.read(lua, |intent| Ok(vector(intent.direction())))
        });
        methods.add_method("aim", |lua, this, ()| {
            this.read(lua, |intent| Ok(vector(intent.aim())))
        });
        methods.add_method("set_aim", |lua, this, direction: Vector| {
            let host = Host::of(lua)?;
            if host.side != Side::Client || !matches!(this, Self::Current) {
                return Err(Error::runtime("only client scripts can change the aim"));
            }
            let found = angles(from_vector(direction));
            let found = found.ok_or_else(|| Error::runtime("this is no direction"))?;
            if !found.0.is_finite() || !found.1.is_finite() {
                return Err(Error::runtime("this is no direction"));
            }
            host.aim.set(Some(found));
            Ok(())
        });
    }
}
