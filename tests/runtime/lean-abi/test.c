//@ wasmtime-flags = '-Wcomponent-model-map,component-model-fixed-length-lists'
#include "test.h"
#include <math.h>
#include <stdlib.h>
#include <string.h>

bool exports_test_lean_abi_types_check_mixed(exports_test_lean_abi_types_mixed_t *v) {
  bool valid = v->tiny == 255 && v->name.len == 4 && !memcmp(v->name.ptr, "left", 4) &&
    v->big == UINT64_C(0xFEDCBA9876543210) && v->medium == 65535 &&
    v->real == -3.25 && v->other.len == 5 && !memcmp(v->other.ptr, "right", 5) &&
    v->word == UINT32_MAX && v->short_real == 1.5f && v->signed_ == -128 &&
    v->wrapped.value == UINT64_C(0x8000000000000001);
  exports_test_lean_abi_types_mixed_free(v);
  return valid;
}

void exports_test_lean_abi_types_make_mixed(exports_test_lean_abi_types_mixed_t *v) {
  v->tiny = 255;
  test_string_dup(&v->name, "left");
  v->big = UINT64_C(0xFEDCBA9876543210);
  v->medium = 65535;
  v->real = -3.25;
  test_string_dup(&v->other, "right");
  v->word = UINT32_MAX;
  v->short_real = 1.5f;
  v->signed_ = -128;
  v->wrapped.value = UINT64_C(0x8000000000000001);
}

bool exports_test_lean_abi_types_check_boxed(exports_test_lean_abi_types_boxed_t *v) {
  uint32_t f32;
  memcpy(&f32, &v->e.val, sizeof(f32));
  return v->a.is_some && v->a.val == 255 && v->b.is_some && v->b.val == 65535 &&
    v->c.is_some && v->c.val == UINT32_MAX && v->d.is_some && v->d.val == UINT64_MAX &&
    v->e.is_some && f32 == UINT32_C(0x80000000) &&
    v->f.is_some && isnan(v->f.val);
}

void exports_test_lean_abi_types_make_boxed(exports_test_lean_abi_types_boxed_t *v) {
  v->a.is_some = v->b.is_some = v->c.is_some = true;
  v->d.is_some = v->e.is_some = v->f.is_some = true;
  v->a.val = 255;
  v->b.val = 65535;
  v->c.val = UINT32_MAX;
  v->d.val = UINT64_MAX;
  uint32_t f32 = UINT32_C(0x80000000);
  uint64_t f64 = UINT64_C(0x7FF8000000000042);
  memcpy(&v->e.val, &f32, sizeof(f32));
  memcpy(&v->f.val, &f64, sizeof(f64));
}

bool exports_test_lean_abi_types_check_collections(exports_test_lean_abi_types_collections_t *v) {
  bool valid =
    v->bytes.len == 4 && !memcmp(v->bytes.ptr, (uint8_t[]){0, 255, 1, 128}, 4) &&
    v->signed_.len == 3 && v->signed_.ptr[0] == -128 && v->signed_.ptr[1] == 0 &&
    v->signed_.ptr[2] == 127 &&
    v->switches.len == 3 && v->switches.ptr[0] && !v->switches.ptr[1] && !v->switches.ptr[2] &&
    v->fixed.elems[0] == 255 && v->fixed.elems[1] == 0 && v->fixed.elems[2] == 128 &&
    v->rows.len == 2 && v->rows.ptr[0].id == 65535 &&
    v->rows.ptr[0].value.is_some && v->rows.ptr[0].value.val == UINT64_MAX &&
    v->rows.ptr[1].id == 7 && !v->rows.ptr[1].value.is_some &&
    v->groups.len == 2 &&
    v->groups.ptr[0].key.len == 7 && !memcmp(v->groups.ptr[0].key.ptr, "present", 7) &&
    v->groups.ptr[0].value.len == 3 &&
    v->groups.ptr[0].value.ptr[0].is_some && v->groups.ptr[0].value.ptr[0].val == UINT64_MAX &&
    !v->groups.ptr[0].value.ptr[1].is_some &&
    v->groups.ptr[0].value.ptr[2].is_some &&
    v->groups.ptr[0].value.ptr[2].val == UINT64_C(0x8000000000000001) &&
    v->groups.ptr[1].key.len == 5 && !memcmp(v->groups.ptr[1].key.ptr, "empty", 5) &&
    v->groups.ptr[1].value.len == 0 &&
    v->matrix.len == 3 && v->matrix.ptr[0].len == 2 &&
    v->matrix.ptr[0].ptr[0] == 0 && v->matrix.ptr[0].ptr[1] == 65535 &&
    v->matrix.ptr[1].len == 0 && v->matrix.ptr[2].len == 1 && v->matrix.ptr[2].ptr[0] == 7;
  exports_test_lean_abi_types_collections_free(v);
  return valid;
}

void exports_test_lean_abi_types_make_collections(exports_test_lean_abi_types_collections_t *v) {
  v->bytes.len = 4;
  v->bytes.ptr = (uint8_t *)malloc(4);
  memcpy(v->bytes.ptr, (uint8_t[]){0, 255, 1, 128}, 4);
  v->signed_.len = 3;
  v->signed_.ptr = (int8_t *)malloc(3);
  memcpy(v->signed_.ptr, (int8_t[]){-128, 0, 127}, 3);
  v->switches.len = 3;
  v->switches.ptr = (bool *)malloc(3 * sizeof(*v->switches.ptr));
  v->switches.ptr[0] = true;
  v->switches.ptr[1] = v->switches.ptr[2] = false;
  v->fixed.elems[0] = 255;
  v->fixed.elems[1] = 0;
  v->fixed.elems[2] = 128;
  v->rows.len = 2;
  v->rows.ptr = (exports_test_lean_abi_types_row_t *)calloc(2, sizeof(*v->rows.ptr));
  v->rows.ptr[0].id = 65535;
  v->rows.ptr[0].value.is_some = true;
  v->rows.ptr[0].value.val = UINT64_MAX;
  v->rows.ptr[1].id = 7;
  v->groups.len = 2;
  v->groups.ptr = (test_map_string_list_option_u64_entry_t *)calloc(2, sizeof(*v->groups.ptr));
  test_string_dup(&v->groups.ptr[0].key, "present");
  v->groups.ptr[0].value.len = 3;
  v->groups.ptr[0].value.ptr = (test_option_u64_t *)calloc(3, sizeof(*v->groups.ptr[0].value.ptr));
  v->groups.ptr[0].value.ptr[0].is_some = true;
  v->groups.ptr[0].value.ptr[0].val = UINT64_MAX;
  v->groups.ptr[0].value.ptr[2].is_some = true;
  v->groups.ptr[0].value.ptr[2].val = UINT64_C(0x8000000000000001);
  test_string_dup(&v->groups.ptr[1].key, "empty");
  v->matrix.len = 3;
  v->matrix.ptr = (test_list_u16_t *)calloc(3, sizeof(*v->matrix.ptr));
  v->matrix.ptr[0].len = 2;
  v->matrix.ptr[0].ptr = (uint16_t *)malloc(2 * sizeof(*v->matrix.ptr[0].ptr));
  v->matrix.ptr[0].ptr[0] = 0;
  v->matrix.ptr[0].ptr[1] = 65535;
  v->matrix.ptr[2].len = 1;
  v->matrix.ptr[2].ptr = (uint16_t *)malloc(sizeof(*v->matrix.ptr[2].ptr));
  v->matrix.ptr[2].ptr[0] = 7;
}
