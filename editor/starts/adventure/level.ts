export default class Level extends Script {
    enemies: Entity[] = [];
    gate = world.find("Gate");

    start() {
        for (const spot of world.each("Name")) {
            if (spot.Name !== "Enemy") continue;
            this.enemies.push(world.spawn({
                Name: "Guard",
                Transform: { translation: spot.position() },
                MeshRenderer: { file: "shapes", mesh: "Person" },
                Character: { walk_speed: 1.5, run_speed: 3.2, faces: "Movement" },
                Scripts: ["scripts/enemy.ts", "scripts/enemy.client.ts"],
            }));
        }
    }

    joined(player: Entity) {
        const saved = game.memory.saved;
        if (!saved) return;
        player.Data.coins = Math.max(player.Data.coins ?? 0, saved.coins);
        player.Data.potions = Math.max(player.Data.potions ?? 0, saved.potions);
    }

    tick() {
        const left = this.enemies.filter((enemy) => enemy.exists()).length;
        this.entity.Data.left = left;
        if (this.gate) this.gate.Usable = left === 0 ? "Go through the gate" : null;
    }
}
