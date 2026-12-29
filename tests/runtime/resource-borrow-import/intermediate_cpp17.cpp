//@ args = '--async-api future'
//@ symmetric-only = true
//@
//@ [lang]
//@ std = 'c++17'

// C++17 variant of intermediate.cpp: `std::future` instead of a coroutine
#include <intermediate_cpp.h>

namespace user = ::exports::test::resource_borrow_import::user;
using ::test::resource_borrow_import::things::Thing;

uint32_t user::One(std::reference_wrapper<const Thing> a) { return a.get().Get(); }

uint32_t user::Two(user::Pair p) {
    return p.a.get().Get() * 100 + p.b.get().Get();
}

uint32_t user::Maybe(std::optional<std::reference_wrapper<const Thing>> a) {
    return a ? a->get().Get() : 0;
}

Thing user::Sum(std::reference_wrapper<const Thing> a, std::reference_wrapper<const Thing> b) {
    return Thing(a.get().Get() + b.get().Get());
}

std::future<uint32_t> user::Later(std::reference_wrapper<const Thing> a) {
    // the borrow is valid until the future is ready
    return std::async(std::launch::async, [a]() { return a.get().Get(); });
}
