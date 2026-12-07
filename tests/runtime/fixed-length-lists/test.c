//@ args = '--rename test:fixed-length-lists/to-test=test'

#include <assert.h>
#include <string.h>
#include <test.h>

void exports_test_list_param(exports_test_array_u32_4_t *a) {
  for (int i = 0; i < 4; i++) assert(a->elems[i] == (uint32_t) (i + 1));
}

void exports_test_list_param2(exports_test_array_array_u32_2_2_t *a) {
  for (int i = 0; i < 2; i++)
    for (int j = 0; j < 2; j++) assert(a->elems[i].elems[j] == (uint32_t) (i * 2 + j + 1));
}

void exports_test_list_param3(exports_test_array_s32_20_t *a) {
  for (int i = 0; i < 20; i++) {
    int32_t v = i + 1;
    assert(a->elems[i] == (i % 2 == 0 ? -v : v));
  }
}

void exports_test_list_result(exports_test_array_u8_8_t *ret) {
  const uint8_t v[8] = {'0', '1', 'A', 'B', 'a', 'b', 128, 255};
  memcpy(ret->elems, v, sizeof(v));
}

void exports_test_list_minmax16(exports_test_array_u16_4_t *a, exports_test_array_s16_4_t *b,
                                exports_test_tuple2_array_u16_4_array_s16_4_t *ret) {
  ret->f0 = *a;
  ret->f1 = *b;
}

void exports_test_list_minmax_float(exports_test_array_f32_2_t *a, exports_test_array_f64_2_t *b,
                                    exports_test_tuple2_array_f32_2_array_f64_2_t *ret) {
  ret->f0 = *a;
  ret->f1 = *b;
}

void exports_test_list_roundtrip(exports_test_array_u8_12_t *a, exports_test_array_u8_12_t *ret) {
  *ret = *a;
}

void exports_test_nested_roundtrip(exports_test_array_array_u32_2_2_t *a,
                                   exports_test_array_array_s32_2_2_t *b,
                                   exports_test_tuple2_array_array_u32_2_2_array_array_s32_2_2_t *ret) {
  ret->f0 = *a;
  ret->f1 = *b;
}

void exports_test_large_roundtrip(exports_test_array_array_u32_2_2_t *a,
                                  exports_test_array_array_s32_4_4_t *b,
                                  exports_test_tuple2_array_array_u32_2_2_array_array_s32_4_4_t *ret) {
  ret->f0 = *a;
  ret->f1 = *b;
}

void exports_test_nightmare_on_cpp(exports_test_array_nested_2_t *a, exports_test_array_nested_2_t *ret) {
  *ret = *a;
}
