#include <assert.h>
#include <string>
#include <test_cpp.h>

namespace i = exports::my::test::i;

static uint32_t started = 0;

uint32_t i::Alive() { return i::Thing::alive; }

uint32_t i::Started() { return started; }

void i::BackpressureSet(bool x) {
    if (x) {
        wit::backpressure_inc();
    } else {
        wit::backpressure_dec();
    }
}

wit::Task<wit::string> i::Describe(wit::string name, wit::vector<Thing::Owned> things,
                                      std::optional<Thing::Owned> maybe, Choice c, Info info) {
    started++;
    assert(things.size() == 2);
    assert(maybe.has_value());
    auto &choice = std::get<Choice::Thing>(c.variants);
    std::string result(name.get_view());
    for (uint32_t v : {things[0]->Value(), things[1]->Value(), (*maybe)->Value(),
                       choice.value->Value()}) {
        result += " " + std::to_string(v);
    }
    result += " " + std::string(info.name.get_view()) + " " + std::to_string(info.thing->Value());
    co_return wit::string::from_view(result);
}

static uint64_t sum(i::Numbers const &n) {
    uint64_t result = n.a + static_cast<uint64_t>(n.b);
    for (uint32_t i : n.c.get_view()) {
        result += i;
    }
    return result;
}

wit::Task<uint64_t> i::Many(Numbers n1, Numbers n2, Numbers n3, Numbers n4, Thing::Owned t,
                               wit::FutureReader<uint32_t> f, uint8_t x) {
    started++;
    { auto dropped = std::move(f); }
    co_return sum(n1) + sum(n2) + sum(n3) + sum(n4) + t->Value() + x;
}

wit::Task<i::Thing::Owned> i::Make(uint32_t v) { co_return Thing::New(v); }

wit::Task<uint32_t> i::Simple() { co_return 42; }
