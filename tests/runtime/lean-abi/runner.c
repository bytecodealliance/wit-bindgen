//@ wasmtime-flags = '-Wcomponent-model-map,component-model-fixed-length-lists'
#include "runner.h"
#include <assert.h>
#include <math.h>
#include <string.h>

void exports_runner_run(void) {
  test_lean_abi_types_mixed_t m = {
    .tiny = 255, .big = UINT64_C(0xFEDCBA9876543210), .medium = 65535,
    .real = -3.25, .word = UINT32_MAX, .short_real = 1.5f, .signed_ = -128,
    .wrapped = { .value = UINT64_C(0x8000000000000001) },
  };
  runner_string_set(&m.name, "left");
  runner_string_set(&m.other, "right");
  assert(test_lean_abi_types_check_mixed(&m));
  test_lean_abi_types_make_mixed(&m);
  assert(m.tiny == 255 && m.big == UINT64_C(0xFEDCBA9876543210));
  assert(m.medium == 65535 && m.real == -3.25 && m.word == UINT32_MAX);
  assert(m.short_real == 1.5f && m.signed_ == -128);
  assert(m.wrapped.value == UINT64_C(0x8000000000000001));
  assert(m.name.len == 4 && !memcmp(m.name.ptr, "left", 4));
  assert(m.other.len == 5 && !memcmp(m.other.ptr, "right", 5));
  test_lean_abi_types_mixed_free(&m);

  test_lean_abi_types_boxed_t b = {
    .a = {true, 255}, .b = {true, 65535}, .c = {true, UINT32_MAX},
    .d = {true, UINT64_MAX}, .e = {true, -0.0f}, .f = {.is_some = true},
  };
  uint64_t nan = UINT64_C(0x7FF8000000000042);
  memcpy(&b.f.val, &nan, sizeof(nan));
  assert(test_lean_abi_types_check_boxed(&b));
  test_lean_abi_types_make_boxed(&b);
  uint32_t f32;
  memcpy(&f32, &b.e.val, sizeof(f32));
  assert(b.a.is_some && b.a.val == 255 && b.b.is_some && b.b.val == 65535);
  assert(b.c.is_some && b.c.val == UINT32_MAX && b.d.is_some && b.d.val == UINT64_MAX);
  assert(b.e.is_some && f32 == UINT32_C(0x80000000));
  assert(b.f.is_some && isnan(b.f.val));

  test_lean_abi_types_collections_t c;
  test_lean_abi_types_make_collections(&c);
  assert(c.bytes.len == 4 && c.bytes.ptr[0] == 0 && c.bytes.ptr[1] == 255);
  assert(c.signed_.len == 3 && c.signed_.ptr[0] == -128 && c.signed_.ptr[2] == 127);
  assert(c.switches.len == 3 && c.switches.ptr[0] && !c.switches.ptr[2]);
  assert(c.fixed.elems[0] == 255 && c.fixed.elems[2] == 128);
  assert(c.rows.len == 2 && c.rows.ptr[0].id == 65535 && !c.rows.ptr[1].value.is_some);
  assert(c.rows.ptr[0].value.is_some && c.rows.ptr[0].value.val == UINT64_MAX);
  assert(c.groups.len == 2 && c.groups.ptr[0].key.len == 7);
  assert(!memcmp(c.groups.ptr[0].key.ptr, "present", 7));
  assert(c.groups.ptr[0].value.len == 3 && !c.groups.ptr[0].value.ptr[1].is_some);
  assert(c.groups.ptr[0].value.ptr[2].val == UINT64_C(0x8000000000000001));
  assert(c.groups.ptr[1].value.len == 0);
  assert(c.matrix.len == 3 && c.matrix.ptr[0].len == 2 && c.matrix.ptr[0].ptr[1] == 65535);
  assert(c.matrix.ptr[1].len == 0 && c.matrix.ptr[2].len == 1 && c.matrix.ptr[2].ptr[0] == 7);
  assert(test_lean_abi_types_check_collections(&c));
  test_lean_abi_types_collections_free(&c);
}
