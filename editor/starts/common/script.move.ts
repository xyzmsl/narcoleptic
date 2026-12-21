export default class Example extends Mover {
    move(input: Input, dt: number) {
        const direction = input.direction();
        this.walk(direction.scale(5), 50);
        this.fall();
        this.turn(direction, 720);
        if (this.grounded && input.pressed("jump")) {
            this.jump(1.2);
        }
    }
}
