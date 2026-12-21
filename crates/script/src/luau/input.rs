use mlua::{LuaString, UserData, UserDataFields, UserDataMethods, Vector};
use narcoleptic_ecs::Entity;

use super::{
    State,
    convert::{from_vector, vector},
};

#[derive(Clone, Copy)]
pub struct InputRef(pub Option<Entity>);

impl UserData for InputRef {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("yaw", |lua, this| {
            let host = &State::of(lua)?.host;
            Ok(host.intent(this.0, |intent| Ok(intent.input.yaw.to_degrees()))?)
        });
        fields.add_field_method_get("pitch", |lua, this| {
            let host = &State::of(lua)?.host;
            Ok(host.intent(this.0, |intent| Ok(intent.input.pitch.to_degrees()))?)
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("held", |lua, this, name: LuaString| {
            Ok(State::of(lua)?.host.held(this.0, &name.to_str()?)?)
        });
        methods.add_method("pressed", |lua, this, name: LuaString| {
            Ok(State::of(lua)?.host.pressed(this.0, &name.to_str()?)?)
        });
        methods.add_method("stick", |lua, this, name: LuaString| {
            let stick = State::of(lua)?.host.stick(this.0, &name.to_str()?)?;
            Ok(vector(stick))
        });
        methods.add_method("direction", |lua, this, ()| {
            let host = &State::of(lua)?.host;
            Ok(host.intent(this.0, |intent| Ok(vector(intent.direction())))?)
        });
        methods.add_method("aim", |lua, this, ()| {
            let host = &State::of(lua)?.host;
            Ok(host.intent(this.0, |intent| Ok(vector(intent.aim())))?)
        });
        methods.add_method("set_aim", |lua, this, direction: Vector| {
            Ok(State::of(lua)?
                .host
                .set_aim(this.0, from_vector(direction))?)
        });
    }
}
