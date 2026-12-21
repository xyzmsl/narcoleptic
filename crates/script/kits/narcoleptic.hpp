#pragma once

#include <stddef.h>
#include <stdint.h>

namespace std {
template <class T>
class initializer_list {
    const T *first = nullptr;
    size_t count = 0;

public:
    constexpr initializer_list() noexcept = default;
    constexpr size_t size() const noexcept { return count; }
    constexpr const T *begin() const noexcept { return first; }
    constexpr const T *end() const noexcept { return first + count; }
};
}

inline void *operator new(size_t, void *place) noexcept { return place; }

namespace narcoleptic {

extern "C" {
__attribute__((import_module("narcoleptic"), import_name("call"))) int64_t nl_outside_call(
    uint32_t op, const uint8_t *arguments, size_t length);
__attribute__((import_module("narcoleptic"), import_name("take"))) void nl_outside_take(
    uint8_t *result);
__attribute__((import_module("narcoleptic"), import_name("failed"))) void nl_outside_failed(
    const char *text, size_t length);
}

template <class T>
struct Plain {
    using Type = T;
};
template <class T>
struct Plain<T &> {
    using Type = T;
};
template <class T>
struct Plain<T &&> {
    using Type = T;
};

template <class T>
constexpr typename Plain<T>::Type &&move(T &&value) {
    return static_cast<typename Plain<T>::Type &&>(value);
}

template <class A, class B>
constexpr bool same = false;
template <class A>
constexpr bool same<A, A> = true;

template <class T>
constexpr T min(T a, T b) {
    return b < a ? b : a;
}
template <class T>
constexpr T max(T a, T b) {
    return a < b ? b : a;
}
template <class T>
constexpr T clamp(T value, T low, T high) {
    return min(max(value, low), high);
}

inline float sqrt(float value) { return __builtin_sqrtf(value); }
inline float abs(float value) { return __builtin_fabsf(value); }
inline float floor(float value) { return __builtin_floorf(value); }
inline float ceil(float value) { return __builtin_ceilf(value); }
inline float round(float value) { return __builtin_rintf(value); }

template <class T>
class List {
    T *items = nullptr;
    size_t count = 0;
    size_t room = 0;

    void reserve(size_t wanted) {
        if (wanted <= room) return;
        size_t bigger = max(wanted, max(room * 2, size_t(4)));
        T *next = static_cast<T *>(::operator new(bigger * sizeof(T)));
        for (size_t i = 0; i < count; i++) {
            new (next + i) T(move(items[i]));
            items[i].~T();
        }
        ::operator delete(items);
        items = next;
        room = bigger;
    }

public:
    List() = default;
    List(std::initializer_list<T> given) {
        for (const T &item : given) push(item);
    }
    List(const List &other) {
        for (const T &item : other) push(item);
    }
    List(List &&other) : items(other.items), count(other.count), room(other.room) {
        other.items = nullptr;
        other.count = other.room = 0;
    }
    List &operator=(List other) {
        T *own = items;
        items = other.items;
        other.items = own;
        size_t size = count;
        count = other.count;
        other.count = size;
        size_t space = room;
        room = other.room;
        other.room = space;
        return *this;
    }
    ~List() {
        clear();
        ::operator delete(items);
    }

    void push(T item) {
        reserve(count + 1);
        new (items + count) T(move(item));
        count++;
    }
    void clear() {
        for (size_t i = 0; i < count; i++) items[i].~T();
        count = 0;
    }
    void remove(size_t place) {
        for (size_t i = place; i + 1 < count; i++) items[i] = move(items[i + 1]);
        if (place < count) items[--count].~T();
    }
    bool contains(const T &wanted) const {
        for (const T &item : *this)
            if (item == wanted) return true;
        return false;
    }
    size_t size() const { return count; }
    bool empty() const { return count == 0; }
    T &operator[](size_t place);
    const T &operator[](size_t place) const { return const_cast<List &>(*this)[place]; }
    T *begin() { return items; }
    T *end() { return items + count; }
    const T *begin() const { return items; }
    const T *end() const { return items + count; }
};

class String {
    List<char> letters;

public:
    String() = default;
    String(const char *text) {
        while (text && *text) letters.push(*text++);
    }
    String(const char *text, size_t length) {
        for (size_t i = 0; i < length; i++) letters.push(text[i]);
    }
    String(bool value) : String(value ? "true" : "false") {}
    String(int value) : String(double(value)) {}
    String(unsigned value) : String(double(value)) {}
    String(unsigned long value) : String(double(value)) {}
    String(long long value) : String(double(value)) {}
    String(float value) : String(double(value)) {}
    String(double value) {
        if (value != value) {
            *this = String("nan");
            return;
        }
        if (value < 0) {
            letters.push('-');
            value = -value;
        }
        if (value > 9e15) {
            *this += String("huge");
            return;
        }
        uint64_t whole = uint64_t(value);
        uint64_t rest = uint64_t((value - double(whole)) * 1e4 + 0.5);
        if (rest >= 10000) {
            whole++;
            rest = 0;
        }
        char digits[24];
        int count = 0;
        do digits[count++] = char('0' + whole % 10);
        while (whole /= 10);
        while (count) letters.push(digits[--count]);
        if (!rest) return;
        letters.push('.');
        for (uint64_t place = 1000; place && rest; place /= 10) {
            letters.push(char('0' + rest / place));
            rest %= place;
        }
    }

    size_t size() const { return letters.size(); }
    bool empty() const { return letters.empty(); }
    const char *begin() const { return letters.begin(); }
    const char *end() const { return letters.end(); }
    String &operator+=(const String &other) {
        for (char letter : other) letters.push(letter);
        return *this;
    }
    bool operator==(const String &other) const {
        if (size() != other.size()) return false;
        for (size_t i = 0; i < size(); i++)
            if (begin()[i] != other.begin()[i]) return false;
        return true;
    }
    bool starts_with(const String &part) const {
        return part.size() <= size() && String(begin(), part.size()) == part;
    }
    bool contains(const String &part) const {
        for (size_t i = 0; i + part.size() <= size(); i++)
            if (String(begin() + i, part.size()) == part) return true;
        return false;
    }
};

inline String operator+(String text, const String &more) { return move(text += more); }

[[noreturn]] inline void fail(const String &text) {
    nl_outside_failed(text.begin(), text.size());
    __builtin_trap();
}

__attribute__((always_inline)) inline void check(bool good, const char *text) {
    if (!good) fail(text);
}

template <class T>
T &List<T>::operator[](size_t place) {
    if (place >= count) fail(String("there is no item ") + String(double(place)) + " in this list");
    return items[place];
}

struct Vector {
    float x = 0;
    float y = 0;
    float z = 0;

    static const Vector ZERO;
    static const Vector ONE;
    static const Vector UP;

    constexpr bool operator==(const Vector &) const = default;
    constexpr Vector operator+(Vector other) const {
        return {x + other.x, y + other.y, z + other.z};
    }
    constexpr Vector operator-(Vector other) const {
        return {x - other.x, y - other.y, z - other.z};
    }
    constexpr Vector operator*(float by) const { return {x * by, y * by, z * by}; }
    constexpr Vector operator*(Vector by) const { return {x * by.x, y * by.y, z * by.z}; }
    constexpr Vector operator/(float by) const { return {x / by, y / by, z / by}; }
    constexpr Vector operator-() const { return {-x, -y, -z}; }
    constexpr Vector &operator+=(Vector other) { return *this = *this + other; }
    constexpr Vector &operator-=(Vector other) { return *this = *this - other; }
    constexpr Vector &operator*=(float by) { return *this = *this * by; }

    constexpr float dot(Vector other) const { return x * other.x + y * other.y + z * other.z; }
    constexpr Vector cross(Vector other) const {
        return {
            y * other.z - z * other.y,
            z * other.x - x * other.z,
            x * other.y - y * other.x,
        };
    }
    float length() const { return sqrt(dot(*this)); }
    float distance(Vector other) const { return (*this - other).length(); }
    Vector normalized() const {
        float size = length();
        return size > 0 ? *this / size : *this;
    }
    constexpr Vector lerp(Vector other, float amount) const {
        return *this + (other - *this) * amount;
    }
};

inline constexpr Vector Vector::ZERO = {0, 0, 0};
inline constexpr Vector Vector::ONE = {1, 1, 1};
inline constexpr Vector Vector::UP = {0, 1, 0};
constexpr Vector operator*(float by, Vector vector) { return vector * by; }

struct Rotation {
    float x = 0;
    float y = 0;
    float z = 0;
    float w = 1;

    static Rotation around(Vector axis, float degrees);
    static Rotation towards(Vector direction);

    constexpr bool operator==(const Rotation &) const = default;
    Vector operator*(Vector vector) const;
    Rotation operator*(Rotation other) const;
    constexpr Rotation inverse() const { return {-x, -y, -z, w}; }
    Vector forward() const { return *this * Vector{0, 0, -1}; }
    Rotation blend(Rotation other, float amount) const;
};

template <class T>
class Maybe {
    bool there = false;
    T value{};

public:
    Maybe() = default;
    Maybe(T given) : there(true), value(move(given)) {}
    explicit operator bool() const { return there; }
    T &operator*() {
        if (!there) fail("there is nothing here");
        return value;
    }
    T *operator->() { return &**this; }
    const T &operator*() const { return *const_cast<Maybe &>(*this); }
    const T *operator->() const { return &**this; }
};

class Value;
class Input;

class Entity {
    static constexpr uint64_t NOBODY = ~uint64_t(0);
    uint64_t bits = NOBODY;
    friend class Value;

public:
    explicit operator bool() const { return bits != NOBODY; }
    bool operator==(const Entity &) const = default;

    bool exists() const;
    Vector position() const;
    Rotation rotation() const;
    Vector eyes() const;
    bool has_input() const;
    Input input() const;
    void send(const String &name, const Value &data) const;
    void send(const String &name, const Value &data, Entity player) const;
    void send(const String &name) const;
    void destroy() const;
    String describe() const;

    Value data(const String &name) const;
    void set_data(const String &name, const Value &value) const;

    template <class T>
    Maybe<T> get() const;
    template <class T>
    bool has() const;
    template <class T>
    void set(const T &part) const;
    template <class T>
    void remove() const;
    template <class T, class F>
    void change(F change) const;
};

struct Item;

class Value {
public:
    enum Kind { NOTHING, BOOL, NUMBER, TEXT, VECTOR, ENTITY, LIST, TABLE, ROTATION, FUNCTION };

private:
    Kind kind = NOTHING;
    double amount = 0;
    Rotation parts;
    Entity who;
    String words;
    List<Value> items;
    List<String> names;

    static void put(List<uint8_t> &out, const void *from, size_t size) {
        for (size_t i = 0; i < size; i++) out.push(static_cast<const uint8_t *>(from)[i]);
    }
    static void put(List<uint8_t> &out, const String &text) {
        uint32_t size = text.size();
        put(out, &size, 4);
        put(out, text.begin(), size);
    }
    template <class T>
    static T take(const uint8_t *&bytes) {
        T value;
        __builtin_memcpy(&value, bytes, sizeof(T));
        bytes += sizeof(T);
        return value;
    }
    static String take_text(const uint8_t *&bytes) {
        uint32_t size = take<uint32_t>(bytes);
        String text(reinterpret_cast<const char *>(bytes), size);
        bytes += size;
        return text;
    }
    static const Value &nothing() {
        static const Value value;
        return value;
    }

public:
    Value() = default;
    Value(bool value) : kind(BOOL), amount(value) {}
    Value(int value) : kind(NUMBER), amount(value) {}
    Value(unsigned value) : kind(NUMBER), amount(value) {}
    Value(unsigned long value) : kind(NUMBER), amount(value) {}
    Value(long long value) : kind(NUMBER), amount(double(value)) {}
    Value(float value) : kind(NUMBER), amount(value) {}
    Value(double value) : kind(NUMBER), amount(value) {}
    Value(const char *text) : kind(TEXT), words(text) {}
    Value(String text) : kind(TEXT), words(move(text)) {}
    Value(Vector value) : kind(VECTOR), parts{value.x, value.y, value.z, 0} {}
    Value(Rotation value) : kind(ROTATION), parts(value) {}
    Value(Entity value) : kind(value ? ENTITY : NOTHING), who(value) {}
    template <class T>
    Value(const List<T> &list) : kind(LIST) {
        for (const T &item : list) items.push(Value(item));
    }

    static Value list(std::initializer_list<Value> items = {}) {
        Value value;
        value.kind = LIST;
        for (const Value &item : items) value.items.push(item);
        return value;
    }
    static Value table(std::initializer_list<Item> items = {});
    static Value function(uint32_t id) {
        Value value(id);
        value.kind = FUNCTION;
        return value;
    }

    Value &set(const String &name, Value value) {
        kind = TABLE;
        for (size_t i = 0; i < names.size(); i++) {
            if (names[i] == name) {
                items[i] = move(value);
                return *this;
            }
        }
        names.push(name);
        items.push(move(value));
        return *this;
    }
    Value &push(Value value) {
        kind = LIST;
        items.push(move(value));
        return *this;
    }

    bool is_nothing() const { return kind == NOTHING; }
    bool is_true() const { return kind == BOOL && amount != 0; }
    float number() const { return float(precise()); }
    double precise() const { return kind == NUMBER ? amount : 0; }
    int whole() const { return int(precise()); }
    const String &text() const { return words; }
    Vector vector() const {
        return kind == VECTOR ? Vector{parts.x, parts.y, parts.z} : Vector{};
    }
    Rotation rotation() const { return kind == ROTATION ? parts : Rotation{}; }
    Entity entity() const { return who; }
    size_t size() const { return items.size(); }
    const Value *begin() const { return items.begin(); }
    const Value *end() const { return items.end(); }
    const Value &operator[](size_t place) const {
        return place < items.size() ? items[place] : nothing();
    }
    const Value &operator[](int place) const { return (*this)[size_t(place)]; }
    const Value &operator[](const char *name) const {
        for (size_t i = 0; i < names.size(); i++)
            if (names[i] == name) return items[i];
        return nothing();
    }

    void write(List<uint8_t> &out) const {
        out.push(uint8_t(kind));
        uint32_t count = items.size();
        uint32_t id = uint32_t(amount);
        switch (kind) {
            case NOTHING: break;
            case BOOL: out.push(amount != 0); break;
            case NUMBER: put(out, &amount, 8); break;
            case TEXT: put(out, words); break;
            case VECTOR: put(out, &parts, 12); break;
            case ENTITY: put(out, &who.bits, 8); break;
            case ROTATION: put(out, &parts, 16); break;
            case FUNCTION: put(out, &id, 4); break;
            case LIST:
            case TABLE:
                put(out, &count, 4);
                for (uint32_t i = 0; i < count; i++) {
                    if (kind == TABLE) put(out, names[i]);
                    items[i].write(out);
                }
        }
    }

    static Value read(const uint8_t *&bytes) {
        Value value;
        value.kind = Kind(take<uint8_t>(bytes));
        switch (value.kind) {
            case NOTHING: break;
            case BOOL: value.amount = take<uint8_t>(bytes); break;
            case NUMBER: value.amount = take<double>(bytes); break;
            case TEXT: value.words = take_text(bytes); break;
            case VECTOR:
                value.parts.x = take<float>(bytes);
                value.parts.y = take<float>(bytes);
                value.parts.z = take<float>(bytes);
                break;
            case ENTITY: value.who.bits = take<uint64_t>(bytes); break;
            case ROTATION: value.parts = take<Rotation>(bytes); break;
            case FUNCTION: value.amount = take<uint32_t>(bytes); break;
            case LIST:
            case TABLE:
                for (uint32_t count = take<uint32_t>(bytes); count; count--) {
                    if (value.kind == TABLE) value.names.push(take_text(bytes));
                    value.items.push(read(bytes));
                }
        }
        return value;
    }
};

struct Item {
    String name;
    Value value;
};

inline Value Value::table(std::initializer_list<Item> items) {
    Value value;
    value.kind = TABLE;
    for (const Item &item : items) value.set(item.name, item.value);
    return value;
}

inline Value call(uint32_t op, std::initializer_list<Value> arguments) {
    List<uint8_t> bytes;
    Value::list(arguments).write(bytes);
    int64_t length = nl_outside_call(op, bytes.begin(), bytes.size());
    size_t size = size_t(length < 0 ? -length - 1 : length);
    uint8_t *result = static_cast<uint8_t *>(::operator new(size + 1));
    nl_outside_take(result);
    if (length < 0) fail(String(reinterpret_cast<const char *>(result), size));
    const uint8_t *next = result;
    Value value = Value::read(next);
    ::operator delete(result);
    return value;
}

inline void from_value(const Value &value, bool &out) { out = value.is_true(); }
inline void from_value(const Value &value, float &out) { out = value.number(); }
inline void from_value(const Value &value, double &out) { out = value.precise(); }
inline void from_value(const Value &value, long long &out) { out = (long long)(value.precise()); }
inline void from_value(const Value &value, String &out) { out = value.text(); }
inline void from_value(const Value &value, Vector &out) { out = value.vector(); }
inline void from_value(const Value &value, Rotation &out) { out = value.rotation(); }
inline void from_value(const Value &value, Entity &out) { out = value.entity(); }
inline void from_value(const Value &value, Value &out) { out = value; }
template <class T>
void from_value(const Value &value, List<T> &out) {
    out.clear();
    for (const Value &item : value) {
        T inner{};
        from_value(item, inner);
        out.push(inner);
    }
}
template <class T>
void from_value(const Value &value, Maybe<T> &out) {
    T inner{};
    if (value.is_nothing()) return;
    from_value(value, inner);
    out = inner;
}
template <class T>
void from_value(const Value &value, T &out)
    requires requires { out.read(value); }
{
    out.read(value);
}

inline Value to_value(const Value &value) { return value; }
template <class T>
Value to_value(const Maybe<T> &value) {
    return value ? to_value(*value) : Value();
}
template <class T>
Value to_value(const T &value)
    requires requires { value.write(); }
{
    return value.write();
}

}

#include "numbers.hpp"
#include "parts.hpp"

namespace narcoleptic {

inline float sin(float value) { return call(op::MATH_SIN, {value}).number(); }
inline float cos(float value) { return call(op::MATH_COS, {value}).number(); }
inline float tan(float value) { return call(op::MATH_TAN, {value}).number(); }
inline float atan2(float y, float x) { return call(op::MATH_ATAN2, {y, x}).number(); }
inline float pow(float base, float power) { return call(op::MATH_POW, {base, power}).number(); }
inline float exp(float value) { return call(op::MATH_EXP, {value}).number(); }

inline Rotation Rotation::around(Vector axis, float degrees) {
    return call(op::ROTATION_AROUND, {axis, degrees}).rotation();
}
inline Rotation Rotation::towards(Vector direction) {
    return call(op::ROTATION_TOWARDS, {direction}).rotation();
}
inline Vector Rotation::operator*(Vector vector) const {
    return call(op::TURN_APPLY, {*this, vector}).vector();
}
inline Rotation Rotation::operator*(Rotation other) const {
    return call(op::TURN_COMBINE, {*this, other}).rotation();
}
inline Rotation Rotation::blend(Rotation other, float amount) const {
    return call(op::TURN_BLEND, {*this, other, amount}).rotation();
}

class Input {
    Entity who;

public:
    Input(Entity who = {}) : who(who) {}
    bool held(const String &name) const { return call(op::INPUT_HELD, {who, name}).is_true(); }
    bool pressed(const String &name) const {
        return call(op::INPUT_PRESSED, {who, name}).is_true();
    }
    Vector stick(const String &name) const { return call(op::INPUT_STICK, {who, name}).vector(); }
    Vector direction() const { return call(op::INPUT_DIRECTION, {who}).vector(); }
    Vector aim() const { return call(op::INPUT_AIM, {who}).vector(); }
    float yaw() const { return call(op::INPUT_YAW, {who}).number(); }
    float pitch() const { return call(op::INPUT_PITCH, {who}).number(); }
    void set_aim(Vector direction) const { call(op::INPUT_SET_AIM, {who, direction}); }
};

inline const Input input;

inline bool Entity::exists() const {
    return *this && call(op::ENTITY_EXISTS, {*this}).is_true();
}
inline Vector Entity::position() const { return call(op::ENTITY_POSITION, {*this}).vector(); }
inline Rotation Entity::rotation() const { return call(op::ENTITY_ROTATION, {*this}).rotation(); }
inline Vector Entity::eyes() const { return call(op::ENTITY_EYES, {*this}).vector(); }
inline bool Entity::has_input() const { return call(op::ENTITY_HAS_INPUT, {*this}).is_true(); }
inline Input Entity::input() const { return Input(*this); }
inline void Entity::send(const String &name, const Value &data, Entity player) const {
    call(op::ENTITY_SEND, {*this, name, data, player});
}
inline void Entity::send(const String &name, const Value &data) const { send(name, data, {}); }
inline void Entity::send(const String &name) const { send(name, Value()); }
inline void Entity::destroy() const { call(op::ENTITY_DESTROY, {*this}); }
inline String Entity::describe() const { return call(op::ENTITY_DESCRIBE, {*this}).text(); }
inline Value Entity::data(const String &name) const {
    return call(op::FIELD_GET, {*this, "Data", name});
}
inline void Entity::set_data(const String &name, const Value &value) const {
    call(op::FIELD_SET, {*this, "Data", name, value});
}
template <class T>
Maybe<T> Entity::get() const {
    Value value = call(op::ENTITY_GET, {*this, T::NAME});
    if (value.is_nothing()) return {};
    T part;
    part.read(value);
    return part;
}
template <class T>
bool Entity::has() const {
    return !call(op::ENTITY_GET, {*this, T::NAME}).is_nothing();
}
template <class T>
void Entity::set(const T &part) const {
    call(op::ENTITY_SET, {*this, T::NAME, part.write()});
}
template <class T>
void Entity::remove() const {
    call(op::ENTITY_SET, {*this, T::NAME, Value()});
}
template <class T, class F>
void Entity::change(F change) const {
    Maybe<T> part = get<T>();
    if (!part) fail(String("this entity has no ") + T::NAME);
    change(*part);
    set(*part);
}

struct Hit {
    Entity entity;
    Vector position;
    Vector normal;
    float distance = 0;
    explicit operator bool() const { return bool(entity); }
};

struct Search {
    List<Entity> ignore;
    float radius = 0;
    Entity seen_by = {};
    Value write() const {
        return Value::table({{"ignore", ignore}, {"radius", radius}, {"seen_by", seen_by}});
    }
};

namespace world {
inline List<Entity> entities(const Value &value) {
    List<Entity> found;
    for (const Value &item : value) found.push(item.entity());
    return found;
}
template <class... T>
Entity spawn(const T &...parts) {
    Value items = Value::table();
    (items.set(T::NAME, parts.write()), ...);
    return call(op::WORLD_SPAWN, {items}).entity();
}
inline Entity find(const String &name) { return call(op::WORLD_FIND, {name}).entity(); }
template <class T>
List<Entity> each() {
    return entities(call(op::WORLD_EACH, {T::NAME}));
}
inline List<Entity> players() { return entities(call(op::WORLD_PLAYERS, {})); }
inline Entity player() { return call(op::WORLD_PLAYER, {}).entity(); }
inline double time() { return call(op::WORLD_TIME, {}).precise(); }
inline float gravity() { return call(op::WORLD_GRAVITY, {}).number(); }
inline Hit cast(Vector from, Vector direction, float distance, const Search &search = {}) {
    Value hit = call(op::WORLD_CAST, {from, direction, distance, search.write()});
    return {
        hit["entity"].entity(),
        hit["position"].vector(),
        hit["normal"].vector(),
        hit["distance"].number(),
    };
}
inline List<Entity> near(Vector position, float radius, const Search &search = {}) {
    return entities(call(op::WORLD_NEAR, {position, radius, search.write()}));
}
}

namespace sound {
inline void play(const String &file, Vector position, float volume = 1) {
    call(op::SOUND_PLAY, {file, position, volume});
}
}

namespace screen {
inline void show(const String &key, const String &text) { call(op::SCREEN_SHOW, {key, text}); }
inline void hide(const String &key) { call(op::SCREEN_SHOW, {key}); }
}

namespace camera {
inline void set(Vector position, Rotation rotation) {
    call(op::CAMERA_SET, {position, rotation});
}
inline void set(Vector position, Rotation rotation, float degrees) {
    call(op::CAMERA_SET, {position, rotation, degrees});
}
inline Vector position() { return call(op::CAMERA_POSITION, {}).vector(); }
inline Rotation rotation() { return call(op::CAMERA_ROTATION, {}).rotation(); }
}

namespace game {
inline void load(const String &scene) { call(op::GAME_LOAD, {scene}); }
inline String scene() { return call(op::GAME_SCENE, {}).text(); }
inline void quit() { call(op::GAME_QUIT, {}); }
inline Value recall(const String &name) { return call(op::MEMORY_GET, {name}); }
inline void remember(const String &name, const Value &value) {
    call(op::MEMORY_SET, {name, value});
}
}

struct Saved {
    bool there = false;
    Value data;
    int version = 0;
    explicit operator bool() const { return there; }
};

namespace save {
inline void write(const String &name, int version, const Value &data) {
    call(op::SAVE_WRITE, {name, version, data});
}
inline Saved read(const String &name) {
    Value found = call(op::SAVE_READ, {name});
    return {!found.is_nothing(), found[0], found[1].whole()};
}
inline List<String> list() {
    List<String> names;
    for (const Value &name : call(op::SAVE_LIST, {})) names.push(name.text());
    return names;
}
inline void remove(const String &name) { call(op::SAVE_DELETE, {name}); }
}

inline void print(const String &text) { call(op::PRINT, {text}); }

inline float random() {
    static uint64_t now = 1;
    now += 0x9E3779B97F4A7C15;
    uint64_t mixed = now;
    mixed = (mixed ^ (mixed >> 30)) * 0xBF58476D1CE4E5B9;
    mixed = (mixed ^ (mixed >> 27)) * 0x94D049BB133111EB;
    return float((mixed ^ (mixed >> 31)) >> 40) / float(1 << 24);
}

struct Action {
    uint32_t owner = 0;
    virtual ~Action() = default;
    virtual void run(float value) = 0;
};

uint32_t remember_action(Action *action);

template <class F>
Value action(F call) {
    struct Known : Action {
        F call;
        Known(F call) : call(move(call)) {}
        void run(float value) override {
            if constexpr (requires { call(value); }) {
                call(value);
            } else {
                call();
            }
        }
    };
    return Value::function(remember_action(new Known(move(call))));
}

namespace ui {
class Element {
    Value value;

public:
    Element() = default;
    Element(const char *kind) { value.set("kind", kind); }
    bool empty() const { return value.is_nothing(); }
    const Value &write() const { return value; }
    Element &with(const char *name, Value item) {
        value.set(name, move(item));
        return *this;
    }
    Element &width(float width) { return with("width", width); }
    Element &height(float height) { return with("height", height); }
    Element &gap(float gap) { return with("gap", gap); }
    Element &padding(float padding) { return with("padding", padding); }
    Element &radius(float radius) { return with("radius", radius); }
    Element &size(float size) { return with("size", size); }
    Element &opacity(float opacity) { return with("opacity", opacity); }
    Element &color(Value color) { return with("color", color); }
    Element &background(Value color) { return with("background", color); }
    Element &align(const char *side) { return with("align", side); }
    Element &wrap() { return with("wrap", true); }
    Element &disabled(bool disabled) { return with("disabled", disabled); }
};

inline Element container(const char *kind, const List<Element> &children) {
    Value items = Value::list();
    for (const Element &child : children)
        if (!child.empty()) items.push(child.write());
    return Element(kind).with("children", items);
}
inline Element column(const List<Element> &children) { return container("column", children); }
inline Element row(const List<Element> &children) { return container("row", children); }
inline Element grid(int columns, const List<Element> &children) {
    return container("grid", children).with("columns", columns);
}
inline Element stack(const List<Element> &children) { return container("stack", children); }
inline Element nothing() { return {}; }
inline Element text(const String &text) { return Element("text").with("value", text); }
inline Element bar(float value) { return Element("bar").with("value", value); }
inline Element image(const String &file) { return Element("image").with("value", file); }
inline Element space(float size) { return Element("space").with("value", size); }
template <class F>
Element button(const Element &contents, F clicked) {
    Element button("button");
    return button.with("value", contents.write()).with("clicked", action(move(clicked)));
}
template <class F>
Element button(const char *label, F clicked) {
    return button(text(label), move(clicked));
}
template <class F>
Element button(const String &label, F clicked) {
    return button(text(label), move(clicked));
}
template <class F>
Element slider(float value, F changed) {
    return Element("slider").with("value", value).with("changed", action(move(changed)));
}

class Placement {
    Value value = Value::table();

public:
    Placement &with(const char *name, Value item) {
        value.set(name, move(item));
        return *this;
    }
    const Value &write() const { return value; }
    Placement &offset(Vector offset) { return with("offset", offset); }
    Placement &margin(float margin) { return with("margin", margin); }
    Placement &dim(float dim) { return with("dim", dim); }
    Placement &menu() { return with("menu", true); }
    template <class F>
    Placement &cancelled(F call) {
        return with("cancelled", action(move(call)));
    }
};
inline Placement at(const char *place) { return Placement().with("at", place); }
inline Placement over(Entity entity) { return Placement().with("over", entity); }

inline void show(const String &name, const Element &element, const Placement &placement) {
    call(op::UI_SHOW, {name, element.write(), placement.write()});
}
inline void hide(const String &name) { call(op::UI_HIDE, {name}); }
}

struct Script {
    Entity entity;

    virtual ~Script() = default;
    virtual void start() {}
    virtual void tick(float) {}
    virtual void frame(float) {}
    virtual void touched(Entity) {}
    virtual void left(Entity) {}
    virtual void used(Entity) {}
    virtual void message(const String &, const Value &, Entity) {}
    virtual void joined(Entity) {}
    virtual void leaving(Entity) {}
    virtual void removed() {}
};

struct Mover {
    Entity entity;
    Vector position;
    Vector velocity;
    bool grounded = false;
    Rotation rotation;

    virtual ~Mover() = default;
    virtual void move(Input input, float dt) = 0;

    void load() {
        velocity = call(op::MOVER_VELOCITY, {}).vector();
        grounded = call(op::MOVER_GROUNDED, {}).is_true();
        rotation = call(op::MOVER_ROTATION, {}).rotation();
    }
    void store() const {
        call(op::MOVER_SET_VELOCITY, {velocity});
        call(op::MOVER_SET_GROUNDED, {grounded});
        call(op::MOVER_SET_ROTATION, {rotation});
    }
    void walk(Vector wanted, float acceleration) {
        store();
        call(op::MOVER_WALK, {wanted, acceleration});
        load();
    }
    void fall(float scale = 1) {
        store();
        call(op::MOVER_FALL, {scale});
        load();
    }
    void jump(float height) {
        store();
        call(op::MOVER_JUMP, {height});
        load();
    }
    void turn(Vector direction) {
        store();
        call(op::MOVER_TURN, {direction});
        load();
    }
    void turn(Vector direction, float degrees_per_second) {
        store();
        call(op::MOVER_TURN, {direction, degrees_per_second});
        load();
    }
    Value state(const String &name) const { return call(op::MOVER_STATE, {name}); }
    void set_state(const String &name, const Value &value) const {
        call(op::MOVER_SET_STATE, {name, value});
    }
};

struct Class {
    const char *file;
    uint32_t events;
    Script *(*script)();
    Mover *(*mover)();
};

int add_class(const Class &added);

template <class T>
int add(const char *file) {
    if constexpr (__is_base_of(Mover, T)) {
        return add_class({file, 1 << 9, nullptr, []() -> Mover * { return new T; }});
    } else {
        uint32_t events = 0;
        events |= same<decltype(&T::start), decltype(&Script::start)> ? 0 : 1 << 0;
        events |= same<decltype(&T::tick), decltype(&Script::tick)> ? 0 : 1 << 1;
        events |= same<decltype(&T::frame), decltype(&Script::frame)> ? 0 : 1 << 2;
        events |= same<decltype(&T::touched), decltype(&Script::touched)> ? 0 : 1 << 3;
        events |= same<decltype(&T::left), decltype(&Script::left)> ? 0 : 1 << 4;
        events |= same<decltype(&T::used), decltype(&Script::used)> ? 0 : 1 << 5;
        events |= same<decltype(&T::message), decltype(&Script::message)> ? 0 : 1 << 6;
        events |= same<decltype(&T::joined), decltype(&Script::joined)> ? 0 : 1 << 7;
        events |= same<decltype(&T::leaving), decltype(&Script::leaving)> ? 0 : 1 << 8;
        events |= same<decltype(&T::removed), decltype(&Script::removed)> ? 0 : 1 << 10;
        return add_class({file, events, []() -> Script * { return new T; }, nullptr});
    }
}

}

using namespace narcoleptic;

#define SCRIPT(Class) \
    [[maybe_unused]] void nl_only_one(Class *) {} \
    [[maybe_unused]] static const int nl_added = ::narcoleptic::add<Class>(NARCOLEPTIC_FILE);
