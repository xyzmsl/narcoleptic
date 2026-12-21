#pragma once

#include <narcoleptic.hpp>

inline float twice(float value) { return value * 2; }

class Counter {
    int value = 0;

public:
    int next() { return ++value; }
};
