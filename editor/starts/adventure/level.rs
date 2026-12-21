use narcoleptic::*;

#[derive(Default)]
pub struct Level {
    enemies: Vec<Entity>,
    gate: Option<Entity>,
}

fn guard(place: Vector) -> Entity {
    world::spawn((
        Name::from("Guard"),
        Transform {
            translation: place,
            ..Default::default()
        },
        MeshRenderer {
            file: "shapes".into(),
            mesh: "Person".into(),
        },
        Character {
            walk_speed: 1.5,
            run_speed: 3.2,
            faces: Facing::Movement,
            ..Default::default()
        },
        Scripts(vec![
            "scripts/enemy.rs".into(),
            "scripts/enemy.client.rs".into(),
        ]),
    ))
}

impl Script for Level {
    fn start(&mut self, _: Entity) {
        for spot in world::each::<Name>() {
            if spot.get() == Some(Name::from("Enemy")) {
                self.enemies.push(guard(spot.position()));
            }
        }
        self.gate = world::find("Gate");
    }

    fn joined(&mut self, _: Entity, player: Entity) {
        let saved = game::recall("saved");
        for name in ["coins", "potions"] {
            let most = player.data(name).number().max(saved[name].number());
            player.set_data(name, most);
        }
    }

    fn tick(&mut self, me: Entity, _: f32) {
        let left = self.enemies.iter().filter(|enemy| enemy.exists()).count();
        me.set_data("left", left);
        if let Some(gate) = self.gate {
            if left == 0 {
                gate.set(Usable::from("Go through the gate"));
            } else {
                gate.remove::<Usable>();
            }
        }
    }
}
