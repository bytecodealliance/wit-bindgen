//! The component model's thread builtins, bound when `--generate-threading-helpers` is given.
//!
//! `Thread.spawn` uses libc's `pthread_create`, which also sets up the stack and
//! thread-local storage that Lean needs. The rest are the primitives of cooperative threads, which switch only at the calls that
//! suspend or yield. They are independent of Lean's own `Task`s, which need the threaded
//! `wasm32-wasip3` runtime instead.

use crate::Ctx;
use heck::ToSnakeCase;

fn used(ctx: &Ctx) -> bool {
    ctx.opts.c.generate_threading_helpers
}

/// The Lean operations on threads.
pub fn lean_decls(ctx: &Ctx) -> String {
    if !used(ctx) {
        return String::new();
    }
    format!(
        r#"namespace {root}

-- Cooperative component-model threads. A thread is identified by its index.
namespace Thread
/-- The index of the current thread. -/
@[extern "lean_wit_thread_index"] opaque index : BaseIO UInt32
/-- Yields to other threads and tasks. -/
@[extern "lean_wit_thread_yield"] opaque yield : BaseIO Unit
/-- Starts a new thread running `f`, which can find its index with `index`. -/
@[extern "lean_wit_thread_spawn"] opaque spawn (f : BaseIO Unit) : BaseIO Unit
/-- Suspends the current thread until another resumes it. Returns whether it was cancelled. -/
@[extern "lean_wit_thread_suspend"] opaque suspend : BaseIO UInt32
/-- Schedules a suspended thread to resume. -/
@[extern "lean_wit_thread_resume_later"] opaque resumeLater (thread : UInt32) : BaseIO Unit
/-- Suspends the current thread and switches to `thread`. -/
@[extern "lean_wit_thread_suspend_then_resume"] opaque suspendThenResume (thread : UInt32) : BaseIO UInt32
/-- Yields and switches to `thread`. -/
@[extern "lean_wit_thread_yield_then_resume"] opaque yieldThenResume (thread : UInt32) : BaseIO UInt32
/-- Suspends the current thread and switches to `thread`, which takes over this thread's task. -/
@[extern "lean_wit_thread_suspend_then_promote"] opaque suspendThenPromote (thread : UInt32) : BaseIO UInt32
/-- Yields and switches to `thread`, which takes over this thread's task. -/
@[extern "lean_wit_thread_yield_then_promote"] opaque yieldThenPromote (thread : UInt32) : BaseIO UInt32
end Thread

end {root}

"#,
        root = ctx.root
    )
}

/// The C implementations of the operations.
pub fn bridge(ctx: &Ctx) -> String {
    if !used(ctx) {
        return String::new();
    }
    let snake = ctx.c.world_name().to_snake_case();
    let mut out = format!(
        r#"
// Threads
#include <pthread.h>
// Per-thread runtime state, which `lean.h` does not declare.
void lean_initialize_thread(void);
void lean_finalize_thread(void);

static void *wl_thread_start(void *arg) {{
    lean_object *f = arg;
    lean_initialize_thread();
    lean_dec(lean_apply_1(f, lean_box(0)));
    lean_finalize_thread();
    return NULL;
}}

uint32_t lean_wit_thread_index(void) {{ return {snake}_thread_index(); }}

lean_object *lean_wit_thread_yield(void) {{
    {snake}_thread_yield();
    return lean_box(0);
}}

// Started with `pthread_create` rather than `thread.new-indirect`, as only libc sets up the
// stack and thread-local storage of a new thread.
lean_object *lean_wit_thread_spawn(lean_obj_arg f) {{
    lean_mark_mt(f);
    pthread_t t;
    if (pthread_create(&t, NULL, wl_thread_start, f) != 0) {{
        lean_dec(f);
        lean_internal_panic("failed to start a thread");
    }}
    pthread_detach(t);
    return lean_box(0);
}}

uint32_t lean_wit_thread_suspend(void) {{ return {snake}_thread_suspend(); }}

lean_object *lean_wit_thread_resume_later(uint32_t t) {{
    {snake}_thread_resume_later(t);
    return lean_box(0);
}}
"#
    );
    for (lean, c) in [
        ("suspend_then_resume", "suspend_then_resume"),
        ("yield_then_resume", "yield_then_resume"),
        ("suspend_then_promote", "suspend_then_promote"),
        ("yield_then_promote", "yield_then_promote"),
    ] {
        out.push_str(&format!(
            "\nuint32_t lean_wit_thread_{lean}(uint32_t t) {{ return {snake}_thread_{c}(t); }}\n"
        ));
    }
    out
}
