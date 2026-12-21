use narcoleptic::*;

const CONTROLS: &str = "WASD: run, Space: jump (twice), Shift: dash
Left mouse: shoot, Right mouse: aim
E: use, B: bag, Esc: pause";

#[derive(Default)]
pub struct Title {
    angle: f32,
    found: bool,
    won: Option<i64>,
    help: bool,
}

fn ask(name: &'static str) -> impl Fn(&mut Title, Entity) {
    move |_, me| me.send(name, ())
}

impl Title {
    fn show(&self) {
        let text = match self.won {
            Some(coins) => format!("You made it, with {coins} coins!"),
            None => "Beat the guards and find the gate".into(),
        };
        let mut items = vec![
            ui::text("Two islands").size(76.0).align("center"),
            ui::text(text).align("center").color("#dfe6f2"),
            ui::space(16.0),
        ];
        if self.found {
            items.push(ui::button("Continue", ask("continue")));
        }
        let help = if self.help { "Hide the controls" } else { "Controls" };
        items.extend([
            ui::button("New game", ask("new")),
            ui::button(help, |this: &mut Self, _| {
                this.help = !this.help;
                this.show();
            }),
            ui::button("Quit", |_: &mut Self, _| game::quit()),
        ]);
        if self.help {
            items.push(ui::text(CONTROLS).size(20.0).align("center"));
        }
        let title = ui::column(items).width(460.0).gap(14.0);
        ui::show("title", title, ui::at("center").menu());
    }
}

impl Script for Title {
    fn start(&mut self, me: Entity) {
        self.show();
        me.send("ready", ());
    }

    fn message(&mut self, _: Entity, name: &str, data: Value, _: Option<Entity>) {
        if name == "saved" {
            let won = &data["won"];
            self.found = data["found"].is_true();
            self.won = (!won.is_nothing()).then(|| won.whole());
            self.show();
        }
    }

    fn frame(&mut self, _: Entity, dt: f32) {
        self.angle += dt * 4.0;
        let place = Rotation::around(Vector::UP, self.angle) * vector(0.0, 7.0, 20.0);
        camera::set(place, Rotation::towards(Vector::UP - place), Some(55.0));
    }
}
