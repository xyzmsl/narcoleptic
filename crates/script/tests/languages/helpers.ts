export const double = (value: number): number => value * 2;

export class Counter {
    #value: number = 0;
    next(): number {
        this.#value += 1;
        return this.#value;
    }
}
