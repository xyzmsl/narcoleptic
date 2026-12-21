declare class Vector {
    constructor(x?: number, y?: number, z?: number);
    static readonly zero: Vector;
    static readonly one: Vector;
    static readonly up: Vector;
    readonly x: number;
    readonly y: number;
    readonly z: number;
    add(other: Vector): Vector;
    sub(other: Vector): Vector;
    scale(by: number | Vector): Vector;
    negate(): Vector;
    dot(other: Vector): number;
    cross(other: Vector): Vector;
    length(): number;
    distance(other: Vector): number;
    normalized(): Vector;
    lerp(other: Vector, amount: number): Vector;
    with(change: { x?: number; y?: number; z?: number }): Vector;
    equals(other: Vector): boolean;
}

declare class Rotation {
    private constructor();
    apply(vector: Vector): Vector;
    multiply(other: Rotation): Rotation;
    inverse(): Rotation;
    forward(): Vector;
    blend(other: Rotation, amount: number): Rotation;
    equals(other: Rotation): boolean;
}

declare class Input {
    private constructor();
    readonly yaw: number;
    readonly pitch: number;
    held(name: string): boolean;
    pressed(name: string): boolean;
    stick(name: string): Vector;
    direction(): Vector;
    aim(): Vector;
    set_aim(direction: Vector): void;
}

declare class Script {
    entity: Entity;
    start?(): void;
    tick?(dt: number): void;
    frame?(dt: number): void;
    touched?(other: Entity): void;
    left?(other: Entity): void;
    used?(player: Entity): void;
    message?(name: string, data: any, player: Entity | null): void;
    joined?(player: Entity): void;
    leaving?(player: Entity): void;
    removed?(): void;
}

declare abstract class Mover {
    readonly entity: Entity;
    readonly position: Vector;
    velocity: Vector;
    grounded: boolean;
    rotation: Rotation;
    readonly state: any;
    abstract move(input: Input, dt: number): void;
    walk(velocity: Vector, acceleration: number): void;
    fall(scale?: number): void;
    jump(height: number): void;
    turn(direction: Vector, degrees_per_second?: number): void;
}

interface Search {
    ignore?: Entity | Entity[];
    radius?: number;
    seen_by?: Entity;
}

interface Hit {
    entity: Entity;
    position: Vector;
    normal: Vector;
    distance: number;
}

interface Style {
    width?: number;
    height?: number;
    gap?: number;
    padding?: number;
    color?: Vector | string;
    background?: Vector | string;
    radius?: number;
    size?: number;
    align?: "left" | "top" | "center" | "right" | "bottom";
    opacity?: number;
    wrap?: boolean;
    disabled?: boolean;
    columns?: number;
}

interface UiElement extends Style {
    kind: string;
}

type UiContents = (UiElement | false | null | undefined)[];

interface Placement {
    at?: string;
    over?: Entity;
    offset?: Vector;
    margin?: number;
    menu?: boolean;
    cancelled?: () => void;
    dim?: number;
}

declare const world: {
    spawn(components: Components): Entity;
    find(name: string): Entity | null;
    each(component: keyof Components): Entity[];
    players(): Entity[];
    player(): Entity | null;
    time(): number;
    gravity(): number;
    cast(from: Vector, direction: Vector, distance: number, search?: Search): Hit | null;
    near(position: Vector, radius: number, search?: Search): Entity[];
};

declare const rotation: {
    readonly identity: Rotation;
    around(axis: Vector, degrees: number): Rotation;
    towards(direction: Vector): Rotation;
};

declare const sound: {
    play(file: string, position: Vector, volume?: number): void;
};

declare const screen: {
    show(key: string, text: string | number | null): void;
};

declare const input: Input;

declare const camera: {
    set(position: Vector, rotation: Rotation, degrees?: number): void;
    position(): Vector;
    rotation(): Rotation;
};

declare const game: {
    readonly memory: any;
    load(scene: string): void;
    scene(): string;
    quit(): void;
};

declare const save: {
    write(name: string, version: number, data: any): void;
    read(name: string): { data: any; version: number } | null;
    list(): string[];
    delete(name: string): void;
};

declare const ui: {
    show(name: string, element: UiElement, placement?: Placement): void;
    hide(name: string): void;
    column(contents: UiContents, style?: Style): UiElement;
    row(contents: UiContents, style?: Style): UiElement;
    grid(contents: UiContents, style?: Style): UiElement;
    stack(contents: UiContents, style?: Style): UiElement;
    text(text: string | number, style?: Style): UiElement;
    button(label: string | UiElement, clicked: () => void, style?: Style): UiElement;
    bar(value: number, style?: Style): UiElement;
    slider(value: number, changed: (value: number) => void, style?: Style): UiElement;
    image(file: string, style?: Style): UiElement;
    space(size: number): UiElement;
};

declare function print(...values: any[]): void;

declare const console: { log(...values: any[]): void };
