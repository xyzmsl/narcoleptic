export default class Run extends Mover {
    move(input: Input, dt: number) {
        const state = this.state;
        state.air = this.grounded ? 0 : (state.air ?? 0) + dt;
        if (input.pressed("jump") && this.grounded) this.jump(1.5);
        this.walk(input.direction().scale(5), 60);
        this.fall();
        this.turn(input.direction(), 720);
        state.way = this.velocity;
    }
}
