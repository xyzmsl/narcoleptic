use narcoleptic::*;

use crate::helpers::{Counter, double};

fn near(a: Vector, b: Vector) -> bool {
    a.distance(b) < 1e-5
}

#[derive(Default)]
pub struct Everything {
    counter: Counter,
}

impl Script for Everything {
    fn start(&mut self, me: Entity) {
        assert!(!me.has::<Name>() && !me.has::<Collider>() && !me.has::<Parent>());
        me.set(Name::from("Box"));
        me.set(Collider {
            shape: ColliderShape::Box(vector(1.0, 2.0, 3.0)),
            sensor: true,
            ..Default::default()
        });
        assert_eq!(me.get::<Name>(), Some(Name::from("Box")));
        assert!(me.to_string().contains("Box"));
        let collider = me.get::<Collider>().unwrap();
        assert_eq!(collider.shape, ColliderShape::Box(vector(1.0, 2.0, 3.0)));
        assert!(collider.friction > 0.59 && collider.sensor);
        me.change(|collider: &mut Collider| collider.shape = ColliderShape::Hull);
        me.change(|place: &mut Transform| {
            place.translation += vector(0.0, 5.0, 0.0);
            place.rotation = Rotation::around(Vector::UP, 90.0);
        });
        let ahead = me.get::<Transform>().unwrap().rotation.forward();
        assert!(near(ahead, vector(-1.0, 0.0, 0.0)));
        let towards = Rotation::towards(vector(-1.0, 0.0, 0.0));
        assert!(near(towards * vector(0.0, 0.0, -1.0), ahead));
        let none = towards * towards.inverse();
        assert!(near(none.forward(), vector(0.0, 0.0, -1.0)));
        assert!(near(Rotation::IDENTITY.blend(towards, 1.0).forward(), ahead));

        let child = world::spawn((
            Name::from("Child"),
            Parent(Some(me)),
            Transform {
                translation: vector(0.0, 0.0, -2.0),
                ..Default::default()
            },
        ));
        assert_eq!(child.get::<Parent>(), Some(Parent(Some(me))));
        assert_eq!(world::find("Child"), Some(child));
        assert!(near(child.position(), vector(-2.0, 5.0, 0.0)));
        assert!(world::each::<Parent>() == [child] && world::find("Nobody").is_none());
        child.remove::<Name>();
        assert!(!child.has::<Name>());

        assert!(me.data("missing").is_nothing());
        me.set_data("count", 1);
        me.set_data("count", me.data("count").number() + double(1.0));
        me.set_data("label", "hi");
        me.set_data("open", false);
        me.set_data("place", vector(1.0, 2.0, 3.0));
        me.set_data("friend", child);
        assert_eq!(me.data("friend").entity(), Some(child));
        assert_eq!(me.data("label").text(), "hi");
        me.set_data("label", ());
        assert!(me.data("label").is_nothing());

        game::remember("score", 5);
        game::remember("list", vec![1.into(), Value::table([("two", 2.into())])]);
        assert_eq!(game::recall("score").whole(), 5);
        assert_eq!(game::recall("list")[1]["two"].whole(), 2);
        let data = Value::table([("gold", 7.into()), ("names", ["a", "b"].into())]);
        save::write("first", 2, data);
        let (data, version) = save::read("first").unwrap();
        assert!(version == 2 && data["gold"].whole() == 7 && data["names"][1].text() == "b");
        assert!(save::read("other").is_none() && save::list() == ["first"]);
        save::delete("first");
        assert!(save::list().is_empty());

        let (from, down) = (vector(0.0, 50.0, 0.0), vector(0.0, -1.0, 0.0));
        let hit = world::cast(from, down, 100.0, Search::all()).unwrap();
        assert_eq!(hit.entity.get::<Name>().unwrap().0, "Floor");
        assert!(hit.normal.y > 0.9);
        let near = world::near(Vector::ZERO, 5.0, Search::all().ignore(hit.entity));
        assert!(near.is_empty());
        assert!((0..50).all(|_| (0.0..1.0).contains(&random())));
        print("hello from Rust");
        let data = Value::table([("list", [1, 2].into()), ("who", me.into())]);
        me.send("hello", data);
    }

    fn tick(&mut self, me: Entity, dt: f32) {
        me.set_data("ticks", self.counter.next());
        me.set_data("time", world::time() + f64::from(dt));
    }

    fn touched(&mut self, me: Entity, other: Entity) {
        me.set_data("touched", other);
    }

    fn message(&mut self, me: Entity, name: &str, data: Value, player: Option<Entity>) {
        if name == "ask" && data["list"][1].whole() == 2 && data["who"].entity() == Some(me) {
            me.set_data("answer", player);
        }
    }

    fn removed(&mut self, _: Entity) {
        game::remember("removed", true);
    }
}
