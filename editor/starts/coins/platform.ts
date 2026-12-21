export default class Platform extends Script {
    from = this.entity.Transform.translation;
    by: Vector = this.entity.Data.by ?? new Vector(0, 3, 0);
    seconds: number = this.entity.Data.seconds ?? 4;

    tick() {
        const part = 0.5 - 0.5 * Math.cos((world.time() / this.seconds) * Math.PI);
        this.entity.Transform.translation = this.from.add(this.by.scale(part));
    }
}
