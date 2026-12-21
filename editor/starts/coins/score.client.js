export default class Score extends Script {
    tick() {
        if (this.entity !== world.player()) return;
        const left = world.each("Name").filter((other) => other.Name?.startsWith("Coin")).length;
        const coins = this.entity.Data.coins ?? 0;
        const text = left > 0 ? `Coins: ${coins}, ${left} left` : `All done! You found ${coins} coins`;
        screen.show("score", text);
    }
}
