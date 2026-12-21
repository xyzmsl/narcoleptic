use narcoleptic::*;

#[derive(Default)]
pub struct Title;

fn read() -> Option<Value> {
    let (mut data, version) = save::read("adventure")?;
    if version == 1 {
        data.set("potions", 0);
    }
    Some(data)
}

impl Script for Title {
    fn message(&mut self, me: Entity, name: &str, _: Value, _: Option<Entity>) {
        let saved = read();
        match (name, saved) {
            ("ready", saved) => {
                let found = saved.is_some().into();
                let news = Value::table([("found", found), ("won", game::recall("won"))]);
                me.send("saved", news);
            }
            ("continue", Some(saved)) => {
                let level = saved["level"].text().to_owned();
                game::remember("saved", saved);
                game::load(&level);
            }
            ("new", _) => {
                game::remember("saved", ());
                game::remember("won", ());
                game::load("island.scene.ron");
            }
            _ => {}
        }
    }
}
