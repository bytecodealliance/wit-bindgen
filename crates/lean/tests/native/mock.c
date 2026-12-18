#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <lean/lean.h>
#include "out/w.h"
void exports_test_lt_re_acc_destructor(exports_test_lt_re_acc_t *rep);
extern lean_object* lean_test_call_import(void);
extern lean_object* lean_test_call_mp(void);
extern lean_object* lean_test_call_res(void);
static int dropped = 0;
// Stand-ins for the canonical ABI's resource table, normally provided by the
// wasm host.
static exports_test_lt_re_acc_t *table[16]; static int ntable = 1;
exports_test_lt_re_own_acc_t exports_test_lt_re_acc_new(exports_test_lt_re_acc_t *rep) { table[ntable] = rep; return (exports_test_lt_re_own_acc_t){ ntable++ }; }
exports_test_lt_re_acc_t *exports_test_lt_re_acc_rep(exports_test_lt_re_own_acc_t h) { return table[h.__handle]; }
void exports_test_lt_re_acc_drop_own(exports_test_lt_re_own_acc_t h) { exports_test_lt_re_acc_destructor(table[h.__handle]); table[h.__handle] = 0; }
test_lt_ri_own_cnt_t test_lt_ri_constructor_cnt(uint32_t start) { return (test_lt_ri_own_cnt_t){ (int32_t) start }; }
uint32_t test_lt_ri_method_cnt_bump(test_lt_ri_borrow_cnt_t self, uint32_t by) { return self.__handle + by; }
test_lt_ri_own_cnt_t test_lt_ri_static_cnt_make(uint32_t n) { return (test_lt_ri_own_cnt_t){ (int32_t) n }; }
uint32_t test_lt_ri_twice(test_lt_ri_borrow_cnt_t c) { return c.__handle * 2; }
void test_lt_ri_cnt_drop_own(test_lt_ri_own_cnt_t h) { dropped += h.__handle; }
void test_lt_i_mp(w_map_string_u32_t *m, w_map_u32_string_t *ret) {
  ret->len = m->len; ret->ptr = malloc(sizeof(*ret->ptr) * (m->len ? m->len : 1));
  for (size_t i = 0; i < m->len; i++) { ret->ptr[i].key = m->ptr[i].value * 10; w_string_dup_n(&ret->ptr[i].value, (const char*)m->ptr[i].key.ptr, m->ptr[i].key.len); }
}
void test_lt_i_echo(test_lt_i_pt_t *p, test_lt_i_v_t *v, test_lt_i_col_t c, test_lt_i_fl_t f, w_list_string_t *l, w_option_u16_t *o, test_lt_i_result_u32_string_t *r, w_tuple3_u8_string_f64_t *t, w_list_u8_t *b, test_lt_i_pt_t *ret) {
  printf("mock echo: x=%u y=%d name=%.*s tag=%d vx=%u col=%d fl=%d l=%zu[%.*s] some=%d err=%d %.*s t=%u,%.*s,%g b=%zu\n", p->x,p->y,(int)p->name.len,p->name.ptr, v->tag, v->val.d.x, c, f, l->len,(int)l->ptr[1].len,l->ptr[1].ptr,o->is_some,r->is_err,(int)r->val.err.len,r->val.err.ptr,t->f0,(int)t->f1.len,t->f1.ptr,t->f2,b->len);
  ret->x = p->x*2; ret->y = -5; w_string_dup(&ret->name, "mocked");
}
double test_lt_i_num(int64_t a, float b, uint32_t c, bool d) { printf("mock num %ld %g %u %d\n",(long)a,b,c,d); return a+b+c; }
int main(void) {
  w_string_t h; exports_w_hello(&h); printf("hello=%.*s\n",(int)h.len,h.ptr);
  printf("num=%g\n", exports_test_lt_i_num(-3, 1.5f, 'a', true));
  exports_test_lt_i_pt_t p = {41, -4}; w_string_dup(&p.name, "nm");
  exports_test_lt_i_v_t v; v.tag = EXPORTS_TEST_LT_I_V_D; v.val.d = p; w_string_dup(&v.val.d.name,"inner"); v.val.d.x=5; v.val.d.y=-1;
  w_list_string_t l; l.len=2; l.ptr=malloc(2*sizeof(w_string_t)); w_string_dup(&l.ptr[0],"aa"); w_string_dup(&l.ptr[1],"bb");
  w_option_u16_t o = {true, 65535};
  exports_test_lt_i_result_u32_string_t r; r.is_err=false; r.val.ok=77;
  w_tuple3_u8_string_f64_t t; t.f0=200; w_string_dup(&t.f1,"tt"); t.f2=0.25;
  w_list_u8_t b; b.len=3; b.ptr=malloc(3); memcpy(b.ptr,"abc",3);
  exports_test_lt_i_pt_t ret;
  exports_test_lt_i_echo(&p,&v,EXPORTS_TEST_LT_I_COL_B,5,&l,&o,&r,&t,&b,&ret);
  printf("ret x=%u y=%d name=%.*s\n", ret.x, ret.y, (int)ret.name.len, ret.name.ptr);
  { w_map_string_u32_t m; m.len = 2; m.ptr = malloc(2 * sizeof(*m.ptr));
    w_string_dup(&m.ptr[0].key, "x"); m.ptr[0].value = 7; w_string_dup(&m.ptr[1].key, "y"); m.ptr[1].value = 8;
    w_map_u32_string_t r; exports_test_lt_i_mp(&m, &r);
    printf("map:"); for (size_t i = 0; i < r.len; i++) printf(" %u=%.*s", r.ptr[i].key, (int)r.ptr[i].value.len, r.ptr[i].value.ptr); printf("\n"); }
  lean_object *ms = lean_test_call_mp(); printf("mapimport: %s\n", lean_string_cstr(ms));
  { exports_test_lt_re_own_acc_t a = exports_test_lt_re_constructor_acc(100);
    exports_test_lt_re_acc_t *rep = exports_test_lt_re_acc_rep(a); (void) rep;
    uint32_t x = exports_test_lt_re_method_acc_add(exports_test_lt_re_acc_rep(a), 5);
    exports_test_lt_re_own_acc_t b = exports_test_lt_re_mk(7);
    uint32_t y = exports_test_lt_re_peek(exports_test_lt_re_acc_rep(b));
    uint32_t z = exports_test_lt_re_consume(a);
    printf("res: %u %u %u\n", x, y, z);
    exports_test_lt_re_acc_drop_own(b); }
  lean_object *rs = lean_test_call_res(); printf("resimport: %s dropped=%d\n", lean_string_cstr(rs), dropped);
  lean_object *s = lean_test_call_import(); printf("import: %s\n", lean_string_cstr(s));
  return 0;
}
