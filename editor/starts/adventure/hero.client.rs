use narcoleptic::*;

const MARK: f32 = 0.12;
const TRACE: f32 = 0.05;

struct Trace {
    entity: Entity,
    left: f32,
}

#[derive(Default)]
pub struct Hero {
    mark: f32,
    told: Option<f64>,
    traces: Vec<Trace>,
}

impl Hero {
    fn status(&self, me: Entity) {
        let health = me.data("health").number();
        let state = me.get::<CharacterState>().unwrap_or_default();
        let wait = state.0.get("wait").map_or(0.0, Value::number);
        let (coins, potions) = (me.data("coins").whole(), me.data("potions").whole());
        let status = ui::column([
            ui::text(format!("Health {}", health.max(0.0))).size(20.0),
            ui::bar(health / 100.0).height(20.0).color("#e0565b"),
            ui::bar(1.0 - wait / 0.9).height(8.0).color("#5aa9e6"),
            ui::text(format!("Coins {coins}     Potions {potions}")).size(20.0),
        ]);
        let status = status.width(340.0).background("#10141ccc");
        ui::show("status", status, ui::at("bottom left"));
    }

    fn pause(&self) {
        let close = |_: &mut Self, _: Entity| ui::hide("pause");
        let menu = ui::column([
            ui::text("Paused").size(44.0).align("center"),
            ui::button("Go on", close),
            ui::button("Back to the title", |_: &mut Self, me| me.send("leave", ())),
            ui::button("Quit", |_: &mut Self, _| game::quit()),
        ]);
        let menu = menu.width(380.0).gap(12.0).background("#10141cee");
        ui::show("pause", menu, ui::at("center").menu().dim(0.4).cancelled(close));
    }

    fn bag(&self, me: Entity) {
        fn item(name: &str, count: i64, color: &str, clicked: fn(&mut Hero, Entity)) -> ui::Element {
            let picture = ui::stack([]).width(70.0).height(70.0).background(color).radius(35.0);
            let contents = ui::column([
                picture,
                ui::text(name).size(20.0),
                ui::text(count).size(18.0).color("#aab4c8"),
            ]);
            let button = ui::button_with(contents.align("center"), clicked);
            button.width(150.0).height(160.0).disabled(count == 0)
        }
        fn close(_: &mut Hero, _: Entity) {
            ui::hide("bag");
        }
        fn drink(_: &mut Hero, me: Entity) {
            me.send("drink", ());
            ui::hide("bag");
        }
        let (coins, potions) = (me.data("coins").whole(), me.data("potions").whole());
        let items = [
            item("Potion", potions, "#e0565b", drink),
            item("Coins", coins, "#ffd75e", close),
        ];
        let hint = ui::text("A potion heals half of your health").size(18.0).color("#aab4c8");
        let bag = ui::column([ui::text("Bag").size(36.0), ui::grid(2, items), hint]);
        let bag = bag.gap(16.0).background("#10141cee");
        ui::show("bag", bag, ui::at("center").menu().dim(0.3).cancelled(close));
    }
}

impl Script for Hero {
    fn tick(&mut self, me: Entity, dt: f32) {
        self.traces.retain_mut(|trace| {
            trace.left -= dt;
            if trace.left <= 0.0 {
                trace.entity.destroy();
            }
            trace.left > 0.0
        });
        if world::player() != Some(me) {
            return;
        }
        self.mark -= dt;
        if self.mark > 0.0 {
            let mark = ui::text("×").size(54.0).color("#ffd75e");
            ui::show("mark", mark, ui::at("center"));
        } else {
            ui::hide("mark");
        }
        if self.told.is_some_and(|told| world::time() - told > 3.0) {
            self.told = None;
            screen::hide("fell");
        }
        self.status(me);
        if input().pressed("menu") {
            self.pause();
        } else if input().pressed("bag") {
            self.bag(me);
        }
    }

    fn message(&mut self, _: Entity, name: &str, data: Value, _: Option<Entity>) {
        match name {
            "shot" => {
                let from = data["from"].vector();
                let way = data["to"].vector() - from;
                let length = way.length();
                if length < 0.5 {
                    return;
                }
                let entity = world::spawn((
                    MeshRenderer {
                        file: "shapes".into(),
                        mesh: "Box".into(),
                    },
                    Transform {
                        translation: from + way * 0.5,
                        rotation: Rotation::towards(way),
                        scale: vector(0.03, 0.03, length),
                    },
                ));
                self.traces.push(Trace {
                    entity,
                    left: TRACE,
                });
            }
            "hit" => self.mark = MARK,
            "fell" => {
                screen::show("fell", "You were beaten. Try again!");
                self.told = Some(world::time());
            }
            _ => {}
        }
    }
}
