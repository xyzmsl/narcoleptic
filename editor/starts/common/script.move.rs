use narcoleptic::*;

#[derive(Default)]
pub struct Example;

impl Mover for Example {
    fn steer(&mut self, body: &mut Body, input: Input, dt: f32) {
        let direction = input.direction();
        body.walk(direction * 5.0, 50.0);
        body.fall(1.0);
        body.turn(direction, 720.0);
        if body.grounded && input.pressed("jump") {
            body.jump(1.2);
        }
    }
}
