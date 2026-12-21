export default class Pickup extends Script {
    touched(other: Entity) {
        if (!other.Data.hero) return;
        const item = this.entity.Data.item ?? "coins";
        other.Data[item] = (other.Data[item] ?? 0) + 1;
        sound.play("sounds/coin.wav", this.entity.position(), 0.6);
        this.entity.destroy();
    }
}
