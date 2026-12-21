export default class Enemy extends Script {
    tick() {
        const health = this.entity.Data.health ?? 4;
        const bar = ui.bar(health / 4, { width: 90, height: 10, color: "#e0565b" });
        ui.show(String(this.entity), bar, { over: this.entity, offset: new Vector(0, 2.1, 0) });
    }
}
