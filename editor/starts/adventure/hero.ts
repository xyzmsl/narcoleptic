const FULL = 100;
const WAIT = 0.22;
const RANGE = 60;

export default class Hero extends Script {
    home = this.entity.position();
    wait = 0;

    start() {
        const data = this.entity.Data;
        data.hero = true;
        data.health ??= FULL;
        data.coins ??= 0;
        data.potions ??= 0;
    }

    tick(dt: number) {
        const entity = this.entity;
        if (entity.Data.health <= 0) {
            entity.Data.health = FULL;
            entity.Transform.translation = this.home;
            entity.send("fell", null, entity);
            return;
        }
        this.wait = Math.max(this.wait - dt, 0);
        const input = entity.input();
        if (input?.held("fire") && this.wait === 0) {
            this.wait = WAIT;
            this.shoot(input);
        }
    }

    shoot(input: Input) {
        const entity = this.entity;
        const from = entity.eyes();
        const hit = world.cast(from, input.aim(), RANGE, { ignore: entity, seen_by: entity });
        const to = hit ? hit.position : from.add(input.aim().scale(RANGE));
        entity.send("shot", { from: entity.position().add(new Vector(0, 1.3, 0)), to });
        sound.play("sounds/shot.wav", from, 0.5);
        if (hit && hit.entity.Data.enemy) {
            hit.entity.Data.health -= 1;
            entity.send("hit", null, entity);
        }
    }

    message(name: string, _: any, player: Entity | null) {
        const data = this.entity.Data;
        if (player !== this.entity) return;
        if (name === "drink" && data.potions > 0 && data.health < FULL) {
            data.potions -= 1;
            data.health = Math.min(data.health + 50, FULL);
        } else if (name === "leave") {
            game.load("main.scene.ron");
        }
    }
}
