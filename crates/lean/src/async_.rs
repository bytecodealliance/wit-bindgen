//! Futures and streams.
//!
//! Lean code cannot be suspended, so futures and streams are exposed as the
//! component model's low-level operations: starting a read or a write returns
//! a status, which is either final or "blocked", and a blocked operation
//! finishes later with an event delivered through a waitable set. The buffer of
//! an operation lives in a `ReadBuf` or `WriteBuf`, which must be kept alive
//! until the operation finishes.
//!
//! Payloads are converted with the same converters as function parameters. A
//! buffer holds the C representation of the items, and frees what it owns
//! when it is released.

use crate::Ctx;
use crate::bridge::Bridge;
use anyhow::Result;
use std::fmt::Write;
use wit_bindgen_core::wit_parser::*;

/// A future or stream type with helper functions in the C bindings.
struct Helper {
    /// Prefix of the C helper functions.
    name: String,
    stream: bool,
    /// The payload, if any.
    payload: Option<Type>,
    /// The Lean spelling of the payload.
    lean: String,
}

/// The Lean spelling of a payload.
pub fn payload_type(ctx: &Ctx, payload: Option<&Type>) -> Result<String> {
    match payload {
        None => Ok("Unit".into()),
        Some(ty) => crate::lean_gen::lean_type(ctx, ty),
    }
}

fn helpers(ctx: &Ctx) -> Result<Vec<Helper>> {
    let mut out: Vec<Helper> = Vec::new();
    for (id, name) in ctx.c.future_helpers() {
        let (stream, payload) = match &ctx.resolve.types[*id].kind {
            TypeDefKind::Future(p) => (false, p),
            TypeDefKind::Stream(p) => (true, p),
            _ => continue,
        };
        let lean = payload_type(ctx, payload.as_ref())?;
        // Types with the same payload are the same Lean type.
        if out.iter().any(|h| h.stream == stream && h.lean == lean) {
            continue;
        }
        out.push(Helper {
            name: name.clone(),
            stream,
            payload: *payload,
            lean,
        });
    }
    Ok(out)
}

fn kind_name(h: &Helper) -> &'static str {
    if h.stream { "Stream" } else { "Future" }
}

/// The Lean declarations of the types of futures and streams, or nothing if
/// the world does not use any.
pub fn lean_prelude(ctx: &Ctx) -> Result<String> {
    if helpers(ctx)?.is_empty() && !ctx.has_async_imports() && !ctx.has_async_exports() {
        return Ok(String::new());
    }
    Ok(format!(
        "namespace {}\n\n{LEAN_PRELUDE}end {}\n\n",
        ctx.root, ctx.root
    ))
}

/// The operations on each payload type, which come after the types they use.
pub fn lean_ops(ctx: &Ctx) -> Result<String> {
    let helpers = helpers(ctx)?;
    if helpers.is_empty() {
        return Ok(String::new());
    }
    let mut out = String::new();
    writeln!(out, "namespace {}\n", ctx.root)?;
    let mut taken = std::collections::HashSet::new();
    for h in helpers.iter() {
        let kind = kind_name(h);
        let alpha = h.lean.as_str();
        let n = &h.name;
        let read_extra = if h.stream { " → UInt32" } else { "" };
        let ty = |what: &str| format!("{kind}{what} {alpha}");
        writeln!(out, "namespace Raw")?;
        let decls = [
            (
                "new",
                String::new(),
                format!("BaseIO ({} × {})", ty("Reader"), ty("Writer")),
            ),
            (
                "read",
                format!("{}{read_extra} → ", ty("Reader")),
                format!("BaseIO (WaitableStatus × ReadBuf {alpha})"),
            ),
            (
                "write",
                format!("{} → Array {alpha} → ", ty("Writer")),
                format!("BaseIO (WaitableStatus × WriteBuf {alpha})"),
            ),
            (
                "take",
                format!("(@& ReadBuf {alpha}) → UInt32 → "),
                format!("BaseIO (Array {alpha})"),
            ),
            (
                "cancel_read",
                format!("{} → ", ty("Reader")),
                "BaseIO WaitableStatus".to_string(),
            ),
            (
                "cancel_write",
                format!("{} → ", ty("Writer")),
                "BaseIO WaitableStatus".to_string(),
            ),
            (
                "drop_readable",
                format!("{} → ", ty("Reader")),
                "BaseIO Unit".to_string(),
            ),
            (
                "drop_writable",
                format!("{} → ", ty("Writer")),
                "BaseIO Unit".to_string(),
            ),
        ];
        for (op, params, ret) in decls.iter() {
            writeln!(
                out,
                "@[extern \"lean_wit_async_{n}_{op}\"]\nprivate opaque {n}_{op} : {params}{ret}"
            )?;
        }
        writeln!(out, "end Raw\n")?;
        writeln!(
            out,
            "instance : {kind}Ops {alpha} := ⟨Raw.{n}_new, Raw.{n}_read, Raw.{n}_write,\n  Raw.{n}_cancel_read, Raw.{n}_cancel_write, Raw.{n}_drop_readable, Raw.{n}_drop_writable⟩\n"
        )?;
        if taken.insert(alpha.to_string()) {
            writeln!(out, "instance : BufOps {alpha} := ⟨Raw.{n}_take⟩\n")?;
        }
    }
    writeln!(out, "end {}\n", ctx.root)?;
    Ok(out)
}

const LEAN_PRELUDE: &str = r#"/-- The readable end of a future. -/
structure FutureReader (α : Type) where
  handle : UInt32
  deriving Inhabited, BEq, Repr

/-- The writable end of a future. -/
structure FutureWriter (α : Type) where
  handle : UInt32
  deriving Inhabited, BEq, Repr

/-- The readable end of a stream. -/
structure StreamReader (α : Type) where
  handle : UInt32
  deriving Inhabited, BEq, Repr

/-- The writable end of a stream. -/
structure StreamWriter (α : Type) where
  handle : UInt32
  deriving Inhabited, BEq, Repr

/-- How a read or write finished. -/
inductive WaitableState where
  | completed
  | dropped
  | cancelled
  deriving Inhabited, BEq, Repr

/-- The status of a read or write: either blocked, so that it finishes later with an event,
    or finished having transferred `count` items. -/
structure WaitableStatus where
  raw : UInt32
  deriving Inhabited, BEq, Repr

def WaitableStatus.isBlocked (s : WaitableStatus) : Bool := s.raw == 0xFFFFFFFF
def WaitableStatus.state (s : WaitableStatus) : WaitableState :=
  match s.raw &&& 0xf with
  | 1 => .dropped
  | 2 => .cancelled
  | _ => .completed
/-- The number of items transferred. -/
def WaitableStatus.count (s : WaitableStatus) : UInt32 := s.raw >>> 4

opaque ReadBufPointed : NonemptyType
/-- The buffer of a read. Call `release` once the read has finished. -/
def ReadBuf (_α : Type) : Type := ReadBufPointed.type
instance : Nonempty (ReadBuf α) := ReadBufPointed.property

namespace ReadBuf
/-- Marks the end of the read. The buffer is kept alive until this call, which must come after
    the read has finished or has been cancelled. -/
@[extern "lean_wit_slot_release"] opaque release (b : @& ReadBuf α) : BaseIO Unit
end ReadBuf

opaque WriteBufPointed : NonemptyType
/-- The buffer of a write. Call `release` once the write has finished. -/
def WriteBuf (_α : Type) : Type := WriteBufPointed.type
instance : Nonempty (WriteBuf α) := WriteBufPointed.property

namespace WriteBuf
/-- Marks the end of the write. The buffer is kept alive until this call, which must come after
    the write has finished or has been cancelled. -/
@[extern "lean_wit_slot_release"] opaque release (b : @& WriteBuf α) : BaseIO Unit
end WriteBuf

/-- An event delivered by a `WaitableSet`. `code` is a `WaitableStatus` for reads and writes. -/
structure WaitEvent where
  event : UInt32
  waitable : UInt32
  code : UInt32
  deriving Inhabited, BEq, Repr

namespace WaitEvent
def none : UInt32 := 0
def subtask : UInt32 := 1
def streamRead : UInt32 := 2
def streamWrite : UInt32 := 3
def futureRead : UInt32 := 4
def futureWrite : UInt32 := 5
def cancel : UInt32 := 6
def status (e : WaitEvent) : WaitableStatus := ⟨e.code⟩
end WaitEvent

/-- A set of waitables, such as the ends of futures and streams, to wait on. -/
structure WaitableSet where
  handle : UInt32
  deriving Inhabited, BEq, Repr

namespace WaitableSet
@[extern "lean_wit_waitable_set_new"] opaque new : BaseIO WaitableSet
/-- Adds `waitable` to the set, removing it from the set it was in. -/
@[extern "lean_wit_waitable_set_join"] opaque join (set : WaitableSet) (waitable : UInt32) : BaseIO Unit
/-- Removes `waitable` from the set it is in. -/
def leave (waitable : UInt32) : BaseIO Unit := join ⟨0⟩ waitable
/-- Blocks until an event is available. -/
@[extern "lean_wit_waitable_set_wait"] opaque wait (set : WaitableSet) : BaseIO WaitEvent
/-- Returns the available event, if any, with `event = WaitEvent.none` otherwise. -/
@[extern "lean_wit_waitable_set_poll"] opaque poll (set : WaitableSet) : BaseIO WaitEvent
@[extern "lean_wit_waitable_set_drop"] opaque drop (set : WaitableSet) : BaseIO Unit
end WaitableSet

opaque ContPointed : NonemptyType
/-- The rest of a task: what to do with the next event. Make one with `Next.yieldTo` or
    `Next.waitOn`. -/
def Cont : Type := ContPointed.type
instance : Nonempty Cont := ContPointed.property

/-- How an exported async function continues after a step. -/
inductive Next where
  /-- The task is finished. -/
  | exit
  /-- Lets other tasks run, then continues with a `WaitEvent.none` event. -/
  | yield (k : Cont)
  /-- Waits for an event of the set, then continues with it. -/
  | wait (set : WaitableSet) (k : Cont)

unsafe def Cont.ofFnImpl (f : WaitEvent → BaseIO Next) : Cont := unsafeCast f
@[implemented_by Cont.ofFnImpl] opaque Cont.ofFn (f : WaitEvent → BaseIO Next) : Cont

namespace Next
def yieldTo (k : WaitEvent → BaseIO Next) : Next := .yield (Cont.ofFn k)
def waitOn (set : WaitableSet) (k : WaitEvent → BaseIO Next) : Next := .wait set (Cont.ofFn k)
end Next

/-- The state of a `Subtask`. -/
inductive SubtaskState where
  | starting
  | started
  | returned
  | startedCancelled
  | returnedCancelled
  deriving Inhabited, BEq, Repr

opaque SubtaskPointed : NonemptyType
/-- A call of an async import that may still be running. Once the call has returned, `result`
    returns its value. Call `drop` when done with it, after it has finished. -/
def Subtask (_α : Type) : Type := SubtaskPointed.type
instance : Nonempty (Subtask α) := SubtaskPointed.property

namespace Subtask
/-- The handle to join to a `WaitableSet` to be told of progress with `WaitEvent.subtask`. It is
    `0` if the call returned before it was started. -/
@[extern "lean_wit_subtask_handle"] opaque handle (s : @& Subtask α) : BaseIO UInt32
@[extern "lean_wit_subtask_state"] private opaque stateRaw (s : @& Subtask α) : BaseIO UInt32
/-- The state of the call as last reported. -/
def state (s : Subtask α) : BaseIO SubtaskState := do
  return match ← stateRaw s with
  | 0 => .starting
  | 1 => .started
  | 2 => .returned
  | 3 => .startedCancelled
  | _ => .returnedCancelled
/-- Records the `code` of a `WaitEvent.subtask` event for this subtask. -/
@[extern "lean_wit_subtask_update"] opaque update (s : @& Subtask α) (code : UInt32) : BaseIO Unit
/-- Requests cancellation and blocks until the call has stopped, returning its state. -/
@[extern "lean_wit_subtask_cancel"] private opaque cancelRaw (s : @& Subtask α) : BaseIO UInt32
def cancel (s : Subtask α) : BaseIO SubtaskState := do
  let _ ← cancelRaw s
  state s
/-- The value returned by the call, once its state is `returned`. It can be taken once. -/
@[extern "lean_wit_subtask_result"] opaque result (s : @& Subtask α) : BaseIO (Option α)
/-- Releases the handle, which must be done once the call has finished and been removed from
    its `WaitableSet`. -/
@[extern "lean_wit_subtask_drop"] opaque drop (s : @& Subtask α) : BaseIO Unit
end Subtask

class FutureOps (α : Type) where
  new : BaseIO (FutureReader α × FutureWriter α)
  read : FutureReader α → BaseIO (WaitableStatus × ReadBuf α)
  write : FutureWriter α → Array α → BaseIO (WaitableStatus × WriteBuf α)
  cancelRead : FutureReader α → BaseIO WaitableStatus
  cancelWrite : FutureWriter α → BaseIO WaitableStatus
  dropReadable : FutureReader α → BaseIO Unit
  dropWritable : FutureWriter α → BaseIO Unit

class StreamOps (α : Type) where
  new : BaseIO (StreamReader α × StreamWriter α)
  read : StreamReader α → UInt32 → BaseIO (WaitableStatus × ReadBuf α)
  write : StreamWriter α → Array α → BaseIO (WaitableStatus × WriteBuf α)
  cancelRead : StreamReader α → BaseIO WaitableStatus
  cancelWrite : StreamWriter α → BaseIO WaitableStatus
  dropReadable : StreamReader α → BaseIO Unit
  dropWritable : StreamWriter α → BaseIO Unit

namespace Future
/-- Creates a future. -/
def new [FutureOps α] : BaseIO (FutureReader α × FutureWriter α) := FutureOps.new
end Future

namespace FutureReader
/-- Starts reading the value. Once finished, `ReadBuf.take` returns it. -/
def read [FutureOps α] (r : FutureReader α) : BaseIO (WaitableStatus × ReadBuf α) := FutureOps.read r
def cancel [FutureOps α] (r : FutureReader α) : BaseIO WaitableStatus := FutureOps.cancelRead r
def drop [FutureOps α] (r : FutureReader α) : BaseIO Unit := FutureOps.dropReadable r
end FutureReader

namespace FutureWriter
/-- Starts writing the value. -/
def write [FutureOps α] (w : FutureWriter α) (v : α) : BaseIO (WaitableStatus × WriteBuf α) :=
  FutureOps.write w #[v]
def cancel [FutureOps α] (w : FutureWriter α) : BaseIO WaitableStatus := FutureOps.cancelWrite w
def drop [FutureOps α] (w : FutureWriter α) : BaseIO Unit := FutureOps.dropWritable w
end FutureWriter

namespace Stream
/-- Creates a stream. -/
def new [StreamOps α] : BaseIO (StreamReader α × StreamWriter α) := StreamOps.new
end Stream

namespace StreamReader
/-- Starts reading up to `n` items. Once finished, `ReadBuf.take` returns those read. -/
def read [StreamOps α] (r : StreamReader α) (n : UInt32) : BaseIO (WaitableStatus × ReadBuf α) :=
  StreamOps.read r n
def cancel [StreamOps α] (r : StreamReader α) : BaseIO WaitableStatus := StreamOps.cancelRead r
def drop [StreamOps α] (r : StreamReader α) : BaseIO Unit := StreamOps.dropReadable r
end StreamReader

namespace StreamWriter
/-- Starts writing the items. -/
def write [StreamOps α] (w : StreamWriter α) (xs : Array α) : BaseIO (WaitableStatus × WriteBuf α) :=
  StreamOps.write w xs
def cancel [StreamOps α] (w : StreamWriter α) : BaseIO WaitableStatus := StreamOps.cancelWrite w
def drop [StreamOps α] (w : StreamWriter α) : BaseIO Unit := StreamOps.dropWritable w
end StreamWriter

/-- Payload types that can be read from a `ReadBuf`. -/
class BufOps (α : Type) where
  take : ReadBuf α → UInt32 → BaseIO (Array α)

namespace ReadBuf
/-- The first `count` items read, where `count` is `WaitableStatus.count` of the finished read.
    A future's status counts no items; its value is the one item, so use a `count` of 1. -/
def take [BufOps α] (b : ReadBuf α) (count : UInt32) : BaseIO (Array α) := BufOps.take b count
end ReadBuf

"#;

const SUBTASK_RETURNED: u32 = 2;

/// The C bridge for futures and streams, or nothing if the world does not use
/// any.
pub fn bridge(b: &mut Bridge) -> Result<String> {
    let ctx = b.ctx;
    let helpers = helpers(ctx)?;
    let subtasks = ctx.has_async_imports();
    let tasks = ctx.has_async_exports();
    if helpers.is_empty() && !subtasks && !tasks {
        return Ok(String::new());
    }
    let snake = {
        use heck::ToSnakeCase;
        ctx.c.world_name().to_snake_case()
    };
    let mut out = String::new();
    if !helpers.is_empty() {
        out.push_str(&format!(
            r#"
// Futures and streams
typedef struct {{
    void *buf;
    size_t bytes;
    // The items to free, with `free_items`, when the slot is.
    size_t n;
    void (*free_items)(void *, size_t);
}} wl_slot;

static void wl_slot_finalize(void *p) {{
    wl_slot *s = p;
    if (s->free_items && s->n) s->free_items(s->buf, s->n);
    free(s->buf);
    free(s);
}}

static void wl_slot_foreach(void *p, b_lean_obj_arg f) {{
    (void) p;
    (void) f;
}}

static lean_external_class *wl_slot_class(void) {{
    static lean_external_class *c;
    if (!c) c = lean_register_external_class(wl_slot_finalize, wl_slot_foreach);
    return c;
}}

static lean_object *wl_slot_new(size_t bytes) {{
    wl_slot *s = malloc(sizeof(*s));
    s->buf = calloc(1, bytes ? bytes : 1);
    s->bytes = bytes;
    s->n = 0;
    s->free_items = NULL;
    return lean_alloc_external(wl_slot_class(), s);
}}

static wl_slot *wl_slot_get(lean_object *o) {{
    return (wl_slot *) lean_get_external_data(o);
}}

// The buffer must outlive its operation, and this call, which the compiler
// cannot remove, marks where it may be freed.
lean_object *lean_wit_slot_release(b_lean_obj_arg slot) {{
    (void) slot;
    return lean_box(0);
}}

static lean_object *wl_pair(lean_object *a, lean_object *b) {{
    lean_object *p = lean_alloc_ctor(0, 2, 0);
    lean_ctor_set(p, 0, a);
    lean_ctor_set(p, 1, b);
    return p;
}}
"#
        ));
    }
    write!(
        out,
        r#"
uint32_t lean_wit_waitable_set_new(void) {{
    return {snake}_waitable_set_new();
}}

lean_object *lean_wit_waitable_set_join(uint32_t set, uint32_t waitable) {{
    {snake}_waitable_join(waitable, set);
    return lean_box(0);
}}

lean_object *lean_wit_waitable_set_drop(uint32_t set) {{
    {snake}_waitable_set_drop(set);
    return lean_box(0);
}}

static lean_object *wl_event({snake}_event_t *e) {{
    lean_object *o = lean_alloc_ctor(0, 0, 12);
    lean_ctor_set_uint32(o, 0, (uint32_t) e->event);
    lean_ctor_set_uint32(o, 4, e->waitable);
    lean_ctor_set_uint32(o, 8, e->code);
    return o;
}}

lean_object *lean_wit_waitable_set_wait(uint32_t set) {{
    {snake}_event_t e;
    {snake}_waitable_set_wait(set, &e);
    return wl_event(&e);
}}

lean_object *lean_wit_waitable_set_poll(uint32_t set) {{
    {snake}_event_t e;
    {snake}_waitable_set_poll(set, &e);
    return wl_event(&e);
}}
"#
    )?;
    if tasks {
        write!(
            out,
            r#"
// Tasks: calls of async exports. The continuation is kept in the context of the task. Closures
// of `BaseIO` take the world as an additional argument.
#ifdef __wasm_libcall_thread_context__
// libc keeps the thread-local storage and stack pointer in the context slots then.
static _Thread_local lean_object *wl_task_k;
#define wl_task_get() (wl_task_k)
#define wl_task_set(k) (wl_task_k = (k))
#else
#define wl_task_get() ((lean_object *) {snake}_context_get_0())
#define wl_task_set(k) {snake}_context_set_0(k)
#endif

static uint32_t wl_next(lean_object *next) {{
    if (lean_is_scalar(next)) return 0;
    lean_object *k = lean_ctor_get(next, 0);
    lean_inc(k);
    uint32_t code = 1;
    if (lean_obj_tag(next) == 2) {{
        uint32_t set = lean_ctor_get_uint32(next, sizeof(void *));
        code = 2 | (set << 4);
    }}
    lean_dec(next);
    wl_task_set(k);
    return code;
}}

static uint32_t wl_resume({snake}_event_t *e) {{
    lean_object *k = wl_task_get();
    wl_task_set(NULL);
    return wl_next(lean_apply_2(k, wl_event(e), lean_box(0)));
}}
"#
        )?;
    }
    if subtasks {
        write!(
            out,
            r#"
// Subtasks: calls of async imports
typedef struct {{
    uint32_t handle;
    uint32_t state;
    int taken;
    void *call;
    // Converts the result into a Lean value, and frees it.
    lean_object *(*take)(void *call);
    // Frees the call. The result is freed too if `owns_result`.
    void (*cleanup)(void *call, int owns_result);
}} wl_subtask;

static int wl_subtask_owns_result(wl_subtask *s) {{
    return s->state == {SUBTASK_RETURNED} && !s->taken;
}}

static void wl_subtask_finalize(void *p) {{
    wl_subtask *s = p;
    s->cleanup(s->call, wl_subtask_owns_result(s));
    free(s);
}}

static void wl_subtask_foreach(void *p, b_lean_obj_arg f) {{
    (void) p;
    (void) f;
}}

static lean_external_class *wl_subtask_class(void) {{
    static lean_external_class *c;
    if (!c) c = lean_register_external_class(wl_subtask_finalize, wl_subtask_foreach);
    return c;
}}

static lean_object *wl_subtask_new(uint32_t status, void *call,
        lean_object *(*take)(void *), void (*cleanup)(void *, int)) {{
    wl_subtask *s = malloc(sizeof(*s));
    s->handle = status >> 4;
    s->state = status & 0xf;
    s->taken = 0;
    s->call = call;
    s->take = take;
    s->cleanup = cleanup;
    return lean_alloc_external(wl_subtask_class(), s);
}}

static wl_subtask *wl_subtask_get(b_lean_obj_arg o) {{
    return (wl_subtask *) lean_get_external_data(o);
}}

uint32_t lean_wit_subtask_handle(b_lean_obj_arg o) {{
    return wl_subtask_get(o)->handle;
}}

uint32_t lean_wit_subtask_state(b_lean_obj_arg o) {{
    return wl_subtask_get(o)->state;
}}

lean_object *lean_wit_subtask_update(b_lean_obj_arg o, uint32_t code) {{
    wl_subtask_get(o)->state = code & 0xf;
    return lean_box(0);
}}

uint32_t lean_wit_subtask_cancel(b_lean_obj_arg o) {{
    wl_subtask *s = wl_subtask_get(o);
    if (s->handle) s->state = {snake}_subtask_cancel(s->handle) & 0xf;
    return s->state;
}}

lean_object *lean_wit_subtask_drop(b_lean_obj_arg o) {{
    wl_subtask *s = wl_subtask_get(o);
    if (s->handle) {snake}_subtask_drop(s->handle);
    s->handle = 0;
    return lean_box(0);
}}

lean_object *lean_wit_subtask_result(b_lean_obj_arg o) {{
    wl_subtask *s = wl_subtask_get(o);
    if (!wl_subtask_owns_result(s)) return lean_box(0);
    s->taken = 1;
    lean_object *r = lean_alloc_ctor(1, 1, 0);
    lean_ctor_set(r, 0, s->take(s->call));
    return r;
}}
"#
        )?;
    }
    for h in helpers.iter() {
        let n = &h.name;
        // The converters of a named type depend on whether it is imported.
        let imp = match &h.payload {
            Some(Type::Id(id)) => ctx.c.type_name_of(true, *id).is_some(),
            _ => true,
        };
        let (elem, to_boxed, from_stmt, free_stmt) = match &h.payload {
            None => (
                "uint8_t".to_string(),
                "lean_box(0)".to_string(),
                None,
                String::new(),
            ),
            Some(ty) => {
                let c = b.ctype_of(imp, ty)?;
                (
                    c.clone(),
                    b.to_lean_boxed(imp, ty, &format!("((({c}*) buf)[i])"))?,
                    Some(b.from_lean_boxed(imp, ty, "v", &format!("((({c}*) buf)[i])"))?),
                    b.free(imp, ty, &format!("&((({c}*) buf)[i])"))?,
                )
            }
        };
        let size = if h.payload.is_some() {
            format!("sizeof({elem})")
        } else {
            "0".to_string()
        };
        let has_free = !free_stmt.is_empty();
        let free_fn = if has_free {
            write!(
                out,
                "\nstatic void wl_free_items_{n}(void *buf, size_t n) {{\n    for (size_t i = 0; i < n; i++) {{\n        {free_stmt}\n    }}\n}}\n"
            )?;
            format!("wl_free_items_{n}")
        } else {
            "NULL".to_string()
        };
        let read_len = if h.stream { "n" } else { "1" };
        let buf_arg = if h.payload.is_some() {
            "wl_slot_get(slot)->buf"
        } else {
            "NULL"
        };
        // The C helpers take a buffer for a payload and, for streams, a length.
        let read_call = match (h.payload.is_some(), h.stream) {
            (false, false) => format!("{n}_read(r)"),
            (true, false) => format!("{n}_read(r, {buf_arg})"),
            (false, true) => format!("{n}_read(r, n)"),
            (true, true) => format!("{n}_read(r, {buf_arg}, n)"),
        };
        let write_call = match (h.payload.is_some(), h.stream) {
            (false, false) => format!("{n}_write(w)"),
            (true, false) => format!("{n}_write(w, {buf_arg})"),
            (false, true) => format!("{n}_write(w, n)"),
            (true, true) => format!("{n}_write(w, {buf_arg}, n)"),
        };
        let write_len = if h.stream {
            "size_t n = lean_array_size(arr);"
        } else {
            "size_t n = 1;"
        };
        let from_loop = match &from_stmt {
            Some(f) => format!(
                "    for (size_t i = 0; i < n; i++) {{\n        lean_object *v = lean_array_get_core(arr, i);\n        {f}\n    }}\n"
            ),
            None => String::new(),
        };
        write!(
            out,
            r#"
lean_object *lean_wit_async_{n}_new(void) {{
    {n}_writer_t w;
    {n}_t r = {n}_new(&w);
    return wl_pair(lean_box_uint32(r), lean_box_uint32(w));
}}

lean_object *lean_wit_async_{n}_read(uint32_t r{read_params_decl}) {{
    size_t n_items = {read_len};
    lean_object *slot = wl_slot_new({size} * n_items);
    uint32_t st = {read_call};
    return wl_pair(lean_box_uint32(st), slot);
}}

lean_object *lean_wit_async_{n}_write(uint32_t w, lean_object *arr) {{
    {write_len}
    lean_object *slot = wl_slot_new({size} * n);
    {elem} *buf = wl_slot_get(slot)->buf;
    wl_slot_get(slot)->n = n;
    wl_slot_get(slot)->free_items = {free_fn};
{from_loop}    lean_dec(arr);
    uint32_t st = {write_call};
    return wl_pair(lean_box_uint32(st), slot);
}}

lean_object *lean_wit_async_{n}_take(b_lean_obj_arg slot, uint32_t count) {{
    {elem} *buf = wl_slot_get(slot)->buf;
    {take_clamp}
    lean_object *r = lean_alloc_array(count, count);
    for (size_t i = 0; i < count; i++) {{
        lean_array_set_core(r, i, {to_boxed});
    }}
    {take_free}
    return r;
}}

uint32_t lean_wit_async_{n}_cancel_read(uint32_t r) {{
    return {n}_cancel_read(r);
}}

uint32_t lean_wit_async_{n}_cancel_write(uint32_t w) {{
    return {n}_cancel_write(w);
}}

lean_object *lean_wit_async_{n}_drop_readable(uint32_t r) {{
    {n}_drop_readable(r);
    return lean_box(0);
}}

lean_object *lean_wit_async_{n}_drop_writable(uint32_t w) {{
    {n}_drop_writable(w);
    return lean_box(0);
}}
"#,
            read_params_decl = if h.stream { ", uint32_t n" } else { "" },
            take_clamp = if h.payload.is_some() {
                format!(
                    "size_t cap = wl_slot_get(slot)->bytes / {size};\n    if (count > cap) count = cap;"
                )
            } else {
                String::new()
            },
            // The items are copied, so what they own is freed and cannot be taken again.
            take_free = if has_free {
                format!("{free_fn}(buf, count);\n    wl_slot_get(slot)->bytes = 0;")
            } else {
                String::new()
            },
        )?;
    }
    Ok(out)
}
