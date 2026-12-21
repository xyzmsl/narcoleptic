use narcoleptic::*;

pub struct Look {
    volume: f32,
}

impl Default for Look {
    fn default() -> Self {
        Self { volume: 0.5 }
    }
}

impl Look {
    fn draw(&mut self) {
        let loud = if self.volume > 0.9 {
            ui::text("Loud")
        } else {
            ui::nothing()
        };
        let menu = ui::column([
            ui::text("Hello").size(30.0),
            loud,
            ui::button("Play", |this: &mut Self, _| {
                this.volume = 1.0;
                this.draw();
            }),
            ui::slider(self.volume, Self::changed),
        ]);
        let place = ui::at("top left").menu();
        let place = place.cancelled(|_: &mut Self, _| game::quit());
        ui::show("menu", menu.gap(4.0), place);
    }

    fn changed(&mut self, _: Entity, value: f32) {
        self.volume = value;
        screen::show("volume", value);
    }
}

impl Script for Look {
    fn start(&mut self, _: Entity) {
        self.draw();
    }

    fn frame(&mut self, _: Entity, dt: f32) {
        if input().held("fire") {
            input().set_aim(vector(1.0, 0.0, 0.0));
        }
        let turn = Rotation::around(Vector::UP, 90.0);
        camera::set(vector(0.0, 2.0, dt), turn, Some(60.0));
    }
}
