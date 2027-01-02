//@ args = '--rename my:test/i=test'

#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <test.h>

struct exports_test_thing_t {
  uint32_t v;
};

static uint32_t alive = 0;
static uint32_t started = 0;

exports_test_own_thing_t exports_test_constructor_thing(uint32_t v) {
  exports_test_thing_t *thing = (exports_test_thing_t *)malloc(sizeof(exports_test_thing_t));
  assert(thing != NULL);
  thing->v = v;
  alive++;
  return exports_test_thing_new(thing);
}

void exports_test_thing_destructor(exports_test_thing_t *thing) {
  alive--;
  free(thing);
}

uint32_t exports_test_alive(void) { return alive; }

uint32_t exports_test_started(void) { return started; }

void exports_test_backpressure_set(bool x) {
  if (x) {
    test_backpressure_inc();
  } else {
    test_backpressure_dec();
  }
}

// returns the value and drops the thing
static unsigned take(exports_test_own_thing_t thing) {
  unsigned v = exports_test_thing_rep(thing)->v;
  exports_test_thing_drop_own(thing);
  return v;
}

test_callback_code_t exports_test_describe(test_string_t *name,
                                           exports_test_list_own_thing_t *things,
                                           exports_test_own_thing_t *maybe,
                                           exports_test_choice_t *c, exports_test_info_t *i) {
  started++;
  assert(things->len == 2);
  assert(maybe != NULL);
  assert(c->tag == EXPORTS_TEST_CHOICE_THING);

  unsigned thing0 = take(things->ptr[0]);
  unsigned thing1 = take(things->ptr[1]);
  unsigned thing2 = take(*maybe);
  unsigned thing3 = take(c->val.thing);
  unsigned thing4 = take(i->thing);
  size_t size = name->len + i->name.len + 100;
  char *buf = (char *)malloc(size);
  assert(buf != NULL);
  int len = snprintf(buf, size, "%.*s %u %u %u %u %.*s %u", (int)name->len,
                     (const char *)name->ptr, thing0, thing1, thing2, thing3, (int)i->name.len,
                     (const char *)i->name.ptr, thing4);
  assert(len > 0 && (size_t)len < size);

  test_string_free(name);
  exports_test_list_own_thing_free(things);
  exports_test_info_free(i);

  test_string_t ret;
  test_string_dup_n(&ret, buf, len);
  exports_test_describe_return(ret);
  test_string_free(&ret);
  free(buf);
  return TEST_CALLBACK_CODE_EXIT;
}

test_callback_code_t exports_test_describe_callback(test_event_t *event) {
  (void)event;
  abort();
}

static uint64_t sum(const exports_test_numbers_t *n) {
  uint64_t result = n->a + (uint64_t)n->b;
  for (size_t i = 0; i < n->c.len; i++) {
    result += n->c.ptr[i];
  }
  return result;
}

test_callback_code_t exports_test_many(exports_test_numbers_t *n1, exports_test_numbers_t *n2,
                                       exports_test_numbers_t *n3, exports_test_numbers_t *n4,
                                       exports_test_own_thing_t t, exports_test_future_u32_t f, uint8_t x) {
  started++;
  exports_test_future_u32_drop_readable(f);
  uint64_t result = sum(n1) + sum(n2) + sum(n3) + sum(n4) + take(t) + x;
  exports_test_numbers_free(n1);
  exports_test_numbers_free(n2);
  exports_test_numbers_free(n3);
  exports_test_numbers_free(n4);
  exports_test_many_return(result);
  return TEST_CALLBACK_CODE_EXIT;
}

test_callback_code_t exports_test_many_callback(test_event_t *event) {
  (void)event;
  abort();
}

test_callback_code_t exports_test_make(uint32_t v) {
  exports_test_make_return(exports_test_constructor_thing(v));
  return TEST_CALLBACK_CODE_EXIT;
}

test_callback_code_t exports_test_make_callback(test_event_t *event) {
  (void)event;
  abort();
}

test_callback_code_t exports_test_simple(void) {
  exports_test_simple_return(42);
  return TEST_CALLBACK_CODE_EXIT;
}

test_callback_code_t exports_test_simple_callback(test_event_t *event) {
  (void)event;
  abort();
}
