const RUN = 6.5;
const DASH = 17;
const DASH_TIME = 0.18;
const DASH_WAIT = 0.9;
const JUMP = 1.5;
const LATE_JUMP = 0.1;
const EARLY_JUMP = 0.12;

export default class Hero extends Mover {
    move(input: Input, dt: number) {
        const state = this.state;
        const direction = input.direction();
        state.air = this.grounded ? 0 : (state.air ?? 0) + dt;
        state.wish = input.pressed("jump") ? EARLY_JUMP : Math.max((state.wish ?? 0) - dt, 0);
        state.wait = Math.max((state.wait ?? 0) - dt, 0);
        if (this.grounded) state.jumps = 0;

        const first = state.air <= LATE_JUMP && state.jumps === 0;
        if (state.wish > 0 && (first || (state.jumps ?? 0) < 2)) {
            state.jumps = first ? 1 : 2;
            state.wish = 0;
            this.jump(JUMP);
        }

        if (input.pressed("dash") && state.wait === 0) {
            const way = direction.length() > 0.1 ? direction : this.rotation.forward();
            state.way = way.normalized();
            state.dash = DASH_TIME;
            state.wait = DASH_WAIT;
        }
        if ((state.dash ?? 0) > 0) {
            state.dash -= dt;
            this.velocity = state.way.scale(DASH);
            this.turn(state.way);
            return;
        }

        this.walk(direction.scale(RUN), this.grounded ? 60 : 25);
        this.fall(this.velocity.y < 0 ? 1.7 : 1);
        if (input.held("fire") || input.held("aim")) {
            this.turn(input.aim(), 1080);
        } else {
            this.turn(direction, 720);
        }
    }
}
