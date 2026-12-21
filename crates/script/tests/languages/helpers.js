export const double = (value) => value * 2;

export class Counter {
    #value = 0;
    next() {
        this.#value += 1;
        return this.#value;
    }
}
