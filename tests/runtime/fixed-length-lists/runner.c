//@ args = '--rename test:fixed-length-lists/to-test=test'
//@ wasmtime-flags = '-Wcomponent-model-fixed-length-lists'

#include <assert.h>
#include <string.h>
#include <runner.h>

void exports_runner_run() {
  {
    test_array_u32_4_t a = {{1, 2, 3, 4}};
    test_list_param(&a);
  }
  {
    test_array_array_u32_2_2_t a = {{{{1, 2}}, {{3, 4}}}};
    test_list_param2(&a);
  }
  {
    test_array_s32_20_t a;
    for (int i = 0; i < 20; i++) a.elems[i] = i % 2 == 0 ? -(i + 1) : i + 1;
    test_list_param3(&a);
  }
  {
    test_array_u8_8_t r;
    test_list_result(&r);
    const uint8_t v[8] = {'0', '1', 'A', 'B', 'a', 'b', 128, 255};
    assert(memcmp(r.elems, v, 8) == 0);
  }
  {
    test_array_u16_4_t a = {{0, 1024, 32768, 65535}};
    test_array_s16_4_t b = {{1, 2048, -32767, -2}};
    test_tuple2_array_u16_4_array_s16_4_t r;
    test_list_minmax16(&a, &b, &r);
    assert(memcmp(&r.f0, &a, sizeof(a)) == 0);
    assert(memcmp(&r.f1, &b, sizeof(b)) == 0);
  }
  {
    test_array_f32_2_t a = {{2.0f, -42.0f}};
    test_array_f64_2_t b = {{0.25, -0.125}};
    test_tuple2_array_f32_2_array_f64_2_t r;
    test_list_minmax_float(&a, &b, &r);
    assert(r.f0.elems[0] == 2.0f && r.f0.elems[1] == -42.0f);
    assert(r.f1.elems[0] == 0.25 && r.f1.elems[1] == -0.125);
  }
  {
    test_array_u8_12_t a = {{'a', 'b', 'c', 'd', 0, 1, 2, 3, 'A', 'B', 'Y', 'Z'}};
    test_array_u8_12_t r;
    test_list_roundtrip(&a, &r);
    assert(memcmp(&r, &a, sizeof(a)) == 0);
  }
  {
    test_array_array_u32_2_2_t a = {{{{1, 5}}, {{42, 1000000}}}};
    test_array_array_s32_2_2_t b = {{{{-1, 3}}, {{-2000000, 4711}}}};
    test_tuple2_array_array_u32_2_2_array_array_s32_2_2_t r;
    test_nested_roundtrip(&a, &b, &r);
    assert(memcmp(&r.f0, &a, sizeof(a)) == 0);
    assert(memcmp(&r.f1, &b, sizeof(b)) == 0);
  }
  {
    test_array_array_u32_2_2_t a = {{{{1, 5}}, {{42, 1000000}}}};
    test_array_array_s32_4_4_t b = {{{{-1, 3, -2, 4}}, {{-2000000, 4711, 99999, -5}},
                                     {{-6, 7, 8, -9}}, {{50, -5, 500, -5000}}}};
    test_tuple2_array_array_u32_2_2_array_array_s32_4_4_t r;
    test_large_roundtrip(&a, &b, &r);
    assert(memcmp(&r.f0, &a, sizeof(a)) == 0);
    assert(memcmp(&r.f1, &b, sizeof(b)) == 0);
  }
  {
    test_array_nested_2_t a = {{{{{1, -1}}}, {{{2, -2}}}}};
    test_array_nested_2_t r;
    test_nightmare_on_cpp(&a, &r);
    assert(r.elems[0].l.elems[0] == 1 && r.elems[0].l.elems[1] == -1);
    assert(r.elems[1].l.elems[0] == 2 && r.elems[1].l.elems[1] == -2);
  }
}
