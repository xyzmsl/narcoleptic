export default class Gate extends Script {
    used(player: Entity) {
        const next = this.entity.Data.next;
        const { coins, potions } = player.Data;
        const saved = { level: next, coins, potions };
        game.memory.saved = saved;
        if (next === "main.scene.ron") {
            save.delete("adventure");
            game.memory.won = coins;
        } else {
            save.write("adventure", 2, saved);
        }
        for (const other of world.players()) {
            other.Data.health = 100;
        }
        game.load(next);
    }
}
