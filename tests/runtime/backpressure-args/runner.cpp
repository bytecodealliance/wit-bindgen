//@ wasmtime-flags = '-Wcomponent-model-async'

#include <assert.h>
#include <runner_cpp.h>
#include <stdio.h>
#include <string>
#ifndef __wasm__
#include <malloc.h>
#endif

using namespace my::test::i;

// Memory in use, on wasm the size of the memory (so leaks have to be large)
static size_t in_use() {
#ifdef __wasm__
    return __builtin_wasm_memory_size(0) * 65536;
#else
    return mallinfo2().uordblks;
#endif
}

static const std::string LONG(10000, 'x');

static wit::string text(std::string const &s) { return wit::string::from_view(s); }

static wit::Task<wit::string> call(std::string const &name) {
    auto things = wit::vector<Thing>::allocate(2);
    things.initialize(0, Thing(1));
    things.initialize(1, Thing(2));
    return Describe(text(name), std::move(things), Thing(3), Choice{Choice::Thing{Thing(4)}},
                    Info{text("info"), Thing(5)});
}

static Numbers numbers(size_t count) {
    auto c = wit::vector<uint32_t>::allocate(count);
    for (size_t i = 0; i < count; ++i) {
        c.initialize(i, 1);
    }
    return Numbers{1, 2.0, std::move(c)};
}

static wit::Task<uint64_t> call_many(size_t count, wit::FutureReader<uint32_t> f) {
    return Many(numbers(count), numbers(count), numbers(count), numbers(count), Thing(5),
                std::move(f), 6);
}

// Runs `f` repeatedly, the memory in use must not grow. The first rounds are for
// memory which is allocated only once.
template <class F> static wit::Task<void> check_leaks(const char *name, F f) {
    size_t before = 0;
    for (int round = 0; round < 60; ++round) {
        if (round == 20) {
            before = in_use();
        }
        co_await f();
        // the executor cleans up completed calls
        for (int i = 0; i < 5; ++i) {
            co_await wit::yield_async();
        }
    }
    size_t after = in_use();
    printf("%s: %ld bytes\n", name, (long)(after - before));
    assert(after <= before);
    assert(Alive() == 0);
}

wit::Task<void> exports::runner::Run() {
    assert((co_await call("direct")).get_view() == "direct 1 2 3 4 info 5");
    assert(Started() == 1 && Alive() == 0);

    // delayed, the second one is cancelled
    BackpressureSet(true);
    {
        auto first = call("first");
        auto third = call("third");
        {
            auto second = call("second");
            assert(!first.done() && !second.done() && !third.done());
            assert(Started() == 1 && Alive() == 15);
        }
        assert(Started() == 1 && Alive() == 10);
        BackpressureSet(false);
        assert((co_await first).get_view() == "first 1 2 3 4 info 5");
        assert((co_await third).get_view() == "third 1 2 3 4 info 5");
        assert(Started() == 3 && Alive() == 0);
    }

    co_await check_leaks("arguments", []() -> wit::Task<void> { co_await call(LONG); });

    co_await check_leaks("arguments in memory", []() -> wit::Task<void> {
        auto [writer, reader] = wit::future_new<uint32_t>();
        uint64_t sum = co_await call_many(5000, std::move(reader));
        assert(sum == 4 * (1 + 2 + 5000) + 5 + 6);
        // the reader was dropped
        assert(!(co_await writer.write(1)));
    });

    BackpressureSet(true);
    co_await check_leaks("cancelled", []() -> wit::Task<void> {
        auto [writer, reader] = wit::future_new<uint32_t>();
        {
            auto described = call(LONG);
            auto many = call_many(5000, std::move(reader));
            assert(!described.done() && !many.done());
        }
        assert(!(co_await writer.write(1)));
    });
    BackpressureSet(false);

    // the result of a completed call is dropped if nobody waits for it
    co_await check_leaks("abandoned results", []() -> wit::Task<void> {
        BackpressureSet(true);
        uint32_t started = Started();
        {
            auto thing = Make(1);
            auto described = call(LONG);
            assert(!thing.done() && !described.done());
            BackpressureSet(false);
            while (Started() == started) {
                co_await wit::yield_async();
            }
        }
    });
}
