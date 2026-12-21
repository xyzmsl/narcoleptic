use narcoleptic::*;

const FULL: f32 = 100.0;
const WAIT: f32 = 0.22;
const RANGE: f32 = 60.0;

#[derive(Default)]
pub struct Hero {
    home: Vector,
    wait: f32,
}

fn shoot(me: Entity, input: Input) {
    let from = me.eyes();
    let search = Search::all().ignore(me).seen_by(me);
    let hit = world::cast(from, input.aim(), RANGE, search);
    let to = hit.as_ref().map_or(from + input.aim() * RANGE, |hit| hit.position);
    let start = me.position() + vector(0.0, 1.3, 0.0);
    me.send("shot", Value::table([("from", start.into()), ("to", to.into())]));
    sound::play("sounds/shot.wav", from, 0.5);
    if let Some(hit) = hit
        && hit.entity.data("enemy").is_true()
    {
        hit.entity.set_data("health", hit.entity.data("health").number() - 1.0);
        me.send_to(me, "hit", ());
    }
}

impl Script for Hero {
    fn start(&mut self, me: Entity) {
        me.set_data("hero", true);
        if me.data("health").is_nothing() {
            me.set_data("health", FULL);
        }
        for name in ["coins", "potions"] {
            me.set_data(name, me.data(name).number());
        }
        self.home = me.position();
    }

    fn tick(&mut self, me: Entity, dt: f32) {
        if me.data("health").number() <= 0.0 {
            me.set_data("health", FULL);
            me.change(|place: &mut Transform| place.translation = self.home);
            me.send_to(me, "fell", ());
            return;
        }
        self.wait = (self.wait - dt).max(0.0);
        if let Some(input) = me.input()
            && input.held("fire")
            && self.wait == 0.0
        {
            self.wait = WAIT;
            shoot(me, input);
        }
    }

    fn message(&mut self, me: Entity, name: &str, _: Value, player: Option<Entity>) {
        if player != Some(me) {
            return;
        }
        let health = me.data("health").number();
        let potions = me.data("potions").number();
        if name == "drink" && potions > 0.0 && health < FULL {
            me.set_data("potions", potions - 1.0);
            me.set_data("health", (health + 50.0).min(FULL));
        } else if name == "leave" {
            game::load("main.scene.ron");
        }
    }
}
