use narcoleptic::*;

const RUN: f32 = 6.5;
const DASH: f32 = 17.0;
const DASH_TIME: f32 = 0.18;
const DASH_WAIT: f32 = 0.9;
const JUMP: f32 = 1.5;
const LATE_JUMP: f32 = 0.1;
const EARLY_JUMP: f32 = 0.12;

#[derive(Default)]
pub struct Hero;

impl Mover for Hero {
    fn steer(&mut self, body: &mut Body, input: Input, dt: f32) {
        let direction = input.direction();
        let mut air = body.state("air").number() + dt;
        let mut wish = (body.state("wish").number() - dt).max(0.0);
        let mut wait = (body.state("wait").number() - dt).max(0.0);
        let mut jumps = body.state("jumps").whole();
        let mut dash = body.state("dash").number();
        if body.grounded {
            air = 0.0;
            jumps = 0;
        }
        if input.pressed("jump") {
            wish = EARLY_JUMP;
        }

        let first = air <= LATE_JUMP && jumps == 0;
        if wish > 0.0 && (first || jumps < 2) {
            jumps = if first { 1 } else { 2 };
            wish = 0.0;
            body.jump(JUMP);
        }

        if input.pressed("dash") && wait == 0.0 {
            let runs = direction.length() > 0.1;
            let way = if runs { direction } else { body.rotation.forward() };
            body.set_state("way", way.normalized());
            dash = DASH_TIME;
            wait = DASH_WAIT;
        }
        let dashes = dash > 0.0;
        body.set_state("air", air);
        body.set_state("wish", wish);
        body.set_state("wait", wait);
        body.set_state("jumps", jumps);
        body.set_state("dash", if dashes { dash - dt } else { dash });
        if dashes {
            let way = body.state("way").vector();
            body.velocity = way * DASH;
            body.turn(way, 1e6);
            return;
        }

        body.walk(direction * RUN, if body.grounded { 60.0 } else { 25.0 });
        body.fall(if body.velocity.y < 0.0 { 1.7 } else { 1.0 });
        if input.held("fire") || input.held("aim") {
            body.turn(input.aim(), 1080.0);
        } else {
            body.turn(direction, 720.0);
        }
    }
}
