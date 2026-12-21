function read(): any {
    const saved = save.read("adventure");
    if (!saved) return null;
    return saved.version === 1 ? { ...saved.data, potions: 0 } : saved.data;
}

export default class Title extends Script {
    message(name: string) {
        const saved = read();
        if (name === "ready") {
            this.entity.send("saved", { found: saved !== null, won: game.memory.won });
        } else if (name === "continue" && saved) {
            game.memory.saved = saved;
            game.load(saved.level);
        } else if (name === "new") {
            game.memory.saved = null;
            game.memory.won = null;
            game.load("island.scene.ron");
        }
    }
}
