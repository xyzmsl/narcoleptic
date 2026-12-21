const SIGHT = 10;
const REACH = 1.5;
const HARM = 12;
const PAUSE = 0.8;
const LOWEST = -15;
const TURNS = [0, 35, -35, 70, -70, 110, -110];

export default class Enemy extends Script {
    pause = 0;
    home = this.entity.position();

    start() {
        this.entity.Data.enemy = true;
        this.entity.Data.health = 4;
    }

    target(): Entity | null {
        const here = this.entity.position();
        let best: Entity | null = null;
        let closest = SIGHT;
        for (const other of world.near(here, SIGHT, { ignore: this.entity })) {
            const distance = other.position().distance(here);
            if (other.Data.hero && distance < closest) {
                best = other;
                closest = distance;
            }
        }
        return best;
    }

    around(way: Vector, target: Entity | null): Vector {
        const entity = this.entity;
        const search = { ignore: target ? [entity, target] : entity };
        const chest = entity.position().add(Vector.up.scale(0.9));
        for (const turn of TURNS) {
            const next = rotation.around(Vector.up, turn).apply(way);
            const wall = world.cast(chest, next, 1.1, search);
            const ground = world.cast(chest.add(next.scale(0.9)), Vector.up.negate(), 5, search);
            if (ground && !wall) return next;
        }
        return Vector.zero;
    }

    tick(dt: number) {
        const entity = this.entity;
        const here = entity.position();
        if (entity.Data.health <= 0 || here.y < LOWEST) {
            sound.play("sounds/impact.wav", here, 0.8);
            entity.destroy();
            return;
        }
        this.pause -= dt;
        const target = this.target();
        const goal = target ? target.position() : this.home;
        let way = goal.sub(here).with({ y: 0 });
        if (target && goal.distance(here) < REACH) {
            way = Vector.zero;
            if (this.pause <= 0) {
                this.pause = PAUSE;
                target.Data.health -= HARM;
                sound.play("sounds/land.wav", goal, 1);
            }
        } else if (way.length() < 0.3) {
            way = Vector.zero;
        } else {
            way = this.around(way.normalized(), target);
        }
        entity.CharacterInput = { direction: way, run: target !== null };
    }
}
