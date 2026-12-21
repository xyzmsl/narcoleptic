#include "narcoleptic.hpp"

extern "C" {
extern uint8_t __heap_base;
void __wasm_call_ctors();

__attribute__((no_builtin("memcpy"))) void *memcpy(void *to, const void *from, size_t size) {
    uint8_t *out = static_cast<uint8_t *>(to);
    const uint8_t *in = static_cast<const uint8_t *>(from);
    while (size--) *out++ = *in++;
    return to;
}

__attribute__((no_builtin("memmove"))) void *memmove(void *to, const void *from, size_t size) {
    uint8_t *out = static_cast<uint8_t *>(to);
    const uint8_t *in = static_cast<const uint8_t *>(from);
    if (out < in) {
        while (size--) *out++ = *in++;
    } else {
        while (size--) out[size] = in[size];
    }
    return to;
}

__attribute__((no_builtin("memset"))) void *memset(void *to, int value, size_t size) {
    uint8_t *out = static_cast<uint8_t *>(to);
    while (size--) *out++ = uint8_t(value);
    return to;
}

void __cxa_pure_virtual() { __builtin_trap(); }
int __cxa_atexit(void (*)(void *), void *, void *) { return 0; }
void *__dso_handle = nullptr;
}

namespace {

constexpr size_t PAGE = 65536;

struct Block {
    Block *next;
};

Block *spare[32];
uintptr_t top = 0;
uintptr_t limit = 0;

void *allocate(size_t size) {
    size_t order = 4;
    while ((size_t(1) << order) < size + 8) {
        if (++order > 26) fail("not enough memory");
    }
    if (Block *block = spare[order]) {
        spare[order] = block->next;
        return block;
    }
    if (!top) {
        top = (reinterpret_cast<uintptr_t>(&__heap_base) + 15) & ~uintptr_t(15);
        limit = __builtin_wasm_memory_size(0) * PAGE;
    }
    size_t whole = size_t(1) << order;
    if (top + whole > limit) {
        size_t pages = (top + whole - limit + PAGE - 1) / PAGE;
        size_t more = max(pages, size_t(16));
        if (__builtin_wasm_memory_grow(0, more) == size_t(-1)) fail("not enough memory");
        limit += more * PAGE;
    }
    uint8_t *start = reinterpret_cast<uint8_t *>(top);
    top += whole;
    *reinterpret_cast<uint64_t *>(start) = order;
    return start + 8;
}

void release(void *place) {
    if (!place) return;
    uint8_t *start = static_cast<uint8_t *>(place) - 8;
    size_t order = size_t(*reinterpret_cast<uint64_t *>(start));
    Block *block = reinterpret_cast<Block *>(place);
    block->next = spare[order];
    spare[order] = block;
}

}

void *operator new(size_t size) { return allocate(size); }
void *operator new[](size_t size) { return allocate(size); }
void operator delete(void *place) noexcept { release(place); }
void operator delete[](void *place) noexcept { release(place); }
void operator delete(void *place, size_t) noexcept { release(place); }
void operator delete[](void *place, size_t) noexcept { release(place); }

namespace narcoleptic {

struct Instance {
    uint32_t id;
    Script *script;
    bool operator==(const Instance &other) const { return id == other.id; }
};

struct KnownAction {
    uint32_t id;
    Action *action;
};

static List<Class> &classes() {
    static List<Class> known;
    return known;
}

static List<Instance> instances;
static List<KnownAction> actions;
static List<uint8_t> sent;
static uint32_t current = 0;
static uint32_t next_action = 0;

int add_class(const Class &added) {
    classes().push(added);
    return 0;
}

uint32_t remember_action(Action *action) {
    action->owner = current;
    actions.push({++next_action, action});
    return next_action;
}

static const Class *find_class(const String &file) {
    for (const Class &known : classes())
        if (file == known.file) return &known;
    return nullptr;
}

static Script *find_script(uint32_t id) {
    size_t low = 0;
    size_t high = instances.size();
    while (low < high) {
        size_t middle = (low + high) / 2;
        if (instances[middle].id < id) {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    return low < instances.size() && instances[low].id == id ? instances[low].script : nullptr;
}

template <class F>
static void drop_actions(F unused) {
    for (size_t i = actions.size(); i > 0; i--) {
        if (unused(actions[i - 1])) {
            delete actions[i - 1].action;
            actions.remove(i - 1);
        }
    }
}

static void event(Script &script, int kind, const Value &sent) {
    const Value &value = sent[2];
    switch (kind) {
        case 0: script.start(); break;
        case 1: script.tick(value.number()); break;
        case 2: script.frame(value.number()); break;
        case 3: script.touched(value.entity()); break;
        case 4: script.left(value.entity()); break;
        case 5: script.used(value.entity()); break;
        case 6: script.message(value.text(), sent[3], sent[4].entity()); break;
        case 7: script.joined(value.entity()); break;
        case 8: script.leaving(value.entity()); break;
        case 10: script.removed(); break;
    }
}

extern "C" {

__attribute__((export_name("nl_begin"))) void nl_begin() { __wasm_call_ctors(); }

__attribute__((export_name("nl_alloc"))) uint8_t *nl_alloc(uint32_t length) {
    sent.clear();
    for (uint32_t i = 0; i < length; i++) sent.push(0);
    return sent.begin();
}

__attribute__((export_name("nl_classes"))) const uint8_t *nl_classes() {
    static List<uint8_t> bytes;
    Value found = Value::list();
    for (const Class &known : classes()) found.push(Value::list({known.file, known.events}));
    List<uint8_t> text;
    found.write(text);
    uint32_t length = text.size();
    for (int i = 0; i < 4; i++) bytes.push(uint8_t(length >> (8 * i)));
    for (uint8_t byte : text) bytes.push(byte);
    return bytes.begin();
}

__attribute__((export_name("nl_functions"))) uint32_t nl_functions() { return actions.size(); }

__attribute__((export_name("nl_event"))) void nl_event(uint32_t kind) {
    const uint8_t *bytes = sent.begin();
    Value sent = Value::read(bytes);
    uint32_t id = uint32_t(sent[0].whole());
    if (kind == 0) {
        current = id;
        const Class *known = find_class(sent[1].text());
        if (!known || !known->script) return;
        Script *script = known->script();
        script->entity = sent[2].entity();
        instances.push({id, script});
    } else if (kind == 1) {
        current = id;
        if (Script *script = find_script(id)) event(*script, sent[1].whole(), sent);
    } else if (kind == 2) {
        const Class *known = find_class(sent[1].text());
        if (!known || !known->mover) return;
        Mover *mover = known->mover();
        mover->entity = sent[2].entity();
        mover->position = call(op::MOVER_POSITION, {}).vector();
        mover->load();
        mover->move(Input(), sent[3].number());
        mover->store();
        delete mover;
    } else if (kind == 3) {
        for (const KnownAction &known : actions) {
            if (known.id != id) continue;
            Action *action = known.action;
            current = action->owner;
            if (find_script(action->owner)) action->run(sent[1].number());
            return;
        }
    } else if (kind == 4) {
        for (size_t i = 0; i < instances.size(); i++) {
            if (instances[i].id != id) continue;
            delete instances[i].script;
            instances.remove(i);
            break;
        }
        drop_actions([&](const KnownAction &known) { return known.action->owner == id; });
    } else if (kind == 5) {
        drop_actions([&](const KnownAction &known) {
            for (const Value &used : sent)
                if (uint32_t(used.whole()) == known.id) return false;
            return true;
        });
    }
}

}

}
