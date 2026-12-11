//@ args = '--rename my:test/i=test'

#include <assert.h>
#include <string.h>
#include <test.h>

test_error_context_t exports_test_make(test_string_t *message) {
  test_error_context_t e = test_error_context_new(message);
  test_string_free(message);
  return e;
}

void exports_test_message(exports_test_context_t *e, test_string_t *ret) {
  test_error_context_debug_message(e->value, ret);
  exports_test_context_free(e);
}
