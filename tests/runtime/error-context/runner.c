//@ args = '--rename my:test/i=test'
//@ wasmtime-flags = '-Wcomponent-model-error-context'

#include <assert.h>
#include <string.h>
#include <runner.h>

void exports_runner_run() {
  runner_string_t msg;
  runner_string_set(&msg, "hello");
  runner_error_context_t e = test_make(&msg);

  runner_string_t out;
  test_message(e, &out);
  // The debug message is up to the host, but is expected to contain the message.
  assert(out.len > 0);
  runner_string_free(&out);
}
