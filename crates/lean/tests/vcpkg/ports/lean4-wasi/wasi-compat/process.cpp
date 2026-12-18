#include "runtime/object.h"
#include "runtime/io.h"
namespace lean {
static obj_res unavailable() { return io_result_mk_error("process operations unsupported in WASI"); }
void initialize_process() {}
void finalize_process() {}
extern "C" {
LEAN_EXPORT obj_res lean_io_process_get_current_dir() { return unavailable(); }
LEAN_EXPORT obj_res lean_io_process_set_current_dir(b_obj_arg) { return unavailable(); }
LEAN_EXPORT uint32_t lean_io_process_get_pid() { return 0; }
LEAN_EXPORT uint64_t lean_io_get_tid() { return 0; }
LEAN_EXPORT obj_res lean_io_process_child_wait(b_obj_arg, b_obj_arg) { return unavailable(); }
LEAN_EXPORT obj_res lean_io_process_child_try_wait(b_obj_arg, b_obj_arg) { return unavailable(); }
LEAN_EXPORT obj_res lean_io_process_child_kill(b_obj_arg, b_obj_arg) { return unavailable(); }
LEAN_EXPORT uint32_t lean_io_process_child_pid(b_obj_arg, b_obj_arg) { return 0; }
LEAN_EXPORT obj_res lean_io_process_child_take_stdin(b_obj_arg, obj_arg child) { lean_dec(child); return unavailable(); }
LEAN_EXPORT obj_res lean_io_process_spawn(obj_arg args) { lean_dec(args); return unavailable(); }
}
}
