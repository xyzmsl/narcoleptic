use gilrs::{Axis, Button, EventType, Gilrs, GilrsBuilder};
use glam::Vec2;

use crate::Input;

const BUTTONS: [Button; 17] = [
    Button::South,
    Button::East,
    Button::North,
    Button::West,
    Button::LeftTrigger,
    Button::LeftTrigger2,
    Button::RightTrigger,
    Button::RightTrigger2,
    Button::Select,
    Button::Start,
    Button::Mode,
    Button::LeftThumb,
    Button::RightThumb,
    Button::DPadUp,
    Button::DPadDown,
    Button::DPadLeft,
    Button::DPadRight,
];

const EXTRA_MAPPINGS: &str = "03000000853200000306000001010000,Nacon Pro Compact,\
a:b0,b:b1,x:b2,y:b3,leftshoulder:b4,rightshoulder:b5,back:b6,start:b7,guide:b8,\
leftstick:b9,rightstick:b10,leftx:a0,lefty:a1,lefttrigger:a2,rightx:a3,righty:a4,\
righttrigger:a5,dpup:h0.1,dpright:h0.2,dpdown:h0.4,dpleft:h0.8,platform:Linux,";

pub struct Gamepads(Option<Gilrs>);

impl Gamepads {
    pub fn new() -> Self {
        Self(
            GilrsBuilder::new()
                .add_mappings(EXTRA_MAPPINGS)
                .build()
                .inspect_err(|error| log::warn!("gamepads can't be used: {error}"))
                .ok(),
        )
    }

    pub fn update(&mut self, input: &mut Input, focused: bool) {
        let Some(gilrs) = &mut self.0 else { return };
        while let Some(event) = gilrs.next_event() {
            match event.event {
                EventType::Connected => {
                    log::info!("gamepad connected: {}", gilrs.gamepad(event.id).name());
                }
                EventType::Disconnected => log::info!("gamepad disconnected"),
                EventType::ButtonPressed(button, _) if focused => {
                    input.set_pad_button(button, true);
                }
                _ => {}
            }
        }
        if !focused {
            return;
        }
        for button in BUTTONS {
            let held = gilrs.gamepads().any(|(_, pad)| pad.is_pressed(button));
            input.set_pad_button(button, held);
        }
        let stick = |x: Axis, y: Axis| {
            gilrs
                .gamepads()
                .map(|(_, pad)| Vec2::new(pad.value(x), pad.value(y)))
                .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
                .unwrap_or_default()
        };
        input.set_sticks(
            stick(Axis::LeftStickX, Axis::LeftStickY),
            stick(Axis::RightStickX, Axis::RightStickY),
        );
    }
}
