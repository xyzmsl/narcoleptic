export default class Coin extends Script {
    touched(other: Entity) {
        if (!other.Character) return;
        other.Data.coins = (other.Data.coins ?? 0) + 1;
        sound.play("sounds/coin.wav", this.entity.position(), 0.6);
        this.entity.destroy();
    }
}
