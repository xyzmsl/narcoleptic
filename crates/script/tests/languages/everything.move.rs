use narcoleptic::*;

#[derive(Default)]
pub struct Run;

impl Mover for Run {
    fn steer(&mut self, body: &mut Body, input: Input, dt: f32) {
        let air = if body.grounded { 0.0 } else { body.state("air").number() + dt };
        body.set_state("air", air);
        if input.pressed("jump") && body.grounded {
            body.jump(1.5);
        }
        body.walk(input.direction() * 5.0, 60.0);
        body.fall(1.0);
        body.turn(input.direction(), 720.0);
        body.set_state("way", body.velocity);
    }
}
