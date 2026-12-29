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

wit::Task<uint32_t> user::Later(std::reference_wrapper<const Thing> a) {
    co_await wit::yield_async();
    co_return a.get().Get();
}
