#include "test.h"
#include <assert.h>

// Native executables do not link the wasm component-type metadata object.
void __component_type_object_force_link_test(void) {}

// Use the independent C fixture as an oracle, not the bridge's inverse.
#define exports_test_lean_abi_types_check_mixed expected_check_mixed
#define exports_test_lean_abi_types_make_mixed expected_make_mixed
#define exports_test_lean_abi_types_check_boxed expected_check_boxed
#define exports_test_lean_abi_types_make_boxed expected_make_boxed
#define exports_test_lean_abi_types_check_collections expected_check_collections
#define exports_test_lean_abi_types_make_collections expected_make_collections
#include "../../../../tests/runtime/lean-abi/test.c"
#undef exports_test_lean_abi_types_check_mixed
#undef exports_test_lean_abi_types_make_mixed
#undef exports_test_lean_abi_types_check_boxed
#undef exports_test_lean_abi_types_make_boxed
#undef exports_test_lean_abi_types_check_collections
#undef exports_test_lean_abi_types_make_collections

int main(void) {
  exports_test_lean_abi_types_mixed_t mixed;
  expected_make_mixed(&mixed);
  assert(exports_test_lean_abi_types_check_mixed(&mixed));
  exports_test_lean_abi_types_make_mixed(&mixed);
  assert(expected_check_mixed(&mixed));

  exports_test_lean_abi_types_boxed_t boxed;
  expected_make_boxed(&boxed);
  assert(exports_test_lean_abi_types_check_boxed(&boxed));
  exports_test_lean_abi_types_make_boxed(&boxed);
  assert(expected_check_boxed(&boxed));

  exports_test_lean_abi_types_collections_t collections;
  expected_make_collections(&collections);
  assert(exports_test_lean_abi_types_check_collections(&collections));
  exports_test_lean_abi_types_make_collections(&collections);
  assert(expected_check_collections(&collections));
  return 0;
}
