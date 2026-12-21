export default class Level extends Script {
    tick() {
        const left = this.entity.Data.left ?? 0;
        screen.show("goal", left > 0 ? `Guards left: ${left}` : "The gate is open");
    }
}
