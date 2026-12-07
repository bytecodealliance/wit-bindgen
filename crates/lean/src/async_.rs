//! Futures and streams.
//!
//! Lean code cannot be suspended, so futures and streams are exposed as the
//! component model's low-level operations: starting a read or a write returns
//! a status, which is either final or "blocked", and a blocked operation
//! finishes later with an event delivered through a waitable set. The buffer of
//! an operation lives in a `ReadBuf` or `WriteBuf`, which must be kept alive
//! until the operation finishes.
//!
//! Only payloads of primitive types, and no payload at all, are supported.

use crate::Ctx;
use crate::repr::*;
use anyhow::{Result, bail};
use std::fmt::Write;
use wit_bindgen_core::wit_parser::*;

/// A future or stream type with helper functions in the C bindings.
struct Helper {
    /// Prefix of the C helper functions.
    name: String,
    stream: bool,
    /// The primitive payload, if any.
    payload: Option<Type>,
}

/// The Lean spelling of a payload, which must be primitive.
pub fn payload_type(ctx: &Ctx, payload: Option<&Type>) -> Result<&'static str> {
    let Some(ty) = payload else {
        return Ok("Unit");
    };
    Ok(match kind_of(ctx.resolve, ty) {
        Kind::Bool => "Bool",
        Kind::U8 => "UInt8",
        Kind::S8 => "Int8",
        Kind::U16 => "UInt16",
        Kind::S16 => "Int16",
        Kind::U32 => "UInt32",
        Kind::S32 => "Int32",
        Kind::U64 => "UInt64",
        Kind::S64 => "Int64",
        Kind::F32 => "Float32",
        Kind::F64 => "Float",
        Kind::Char => "Char",
        _ => bail!(
            "futures and streams of `{}` are not supported by the Lean generator, only those with a primitive payload or none",
            ty_name(ctx.resolve, ty)
        ),
    })
}

fn ty_name(resolve: &Resolve, ty: &Type) -> String {
    let mut s = String::new();
    wit_bindgen_c::push_ty_name(resolve, ty, &mut s);
    s
}

/// The primitive type behind `ty` with aliases resolved.
fn prim(resolve: &Resolve, ty: &Type) -> Type {
    match kind_of(resolve, ty) {
        Kind::Bool => Type::Bool,
        Kind::U8 => Type::U8,
        Kind::S8 => Type::S8,
        Kind::U16 => Type::U16,
        Kind::S16 => Type::S16,
        Kind::U32 => Type::U32,
        Kind::S32 => Type::S32,
        Kind::U64 => Type::U64,
        Kind::S64 => Type::S64,
        Kind::F32 => Type::F32,
        Kind::F64 => Type::F64,
        Kind::Char => Type::Char,
        _ => unreachable!("payload checked by `payload_type`"),
    }
}

fn c_type(ty: &Type) -> &'static str {
    match ty {
        Type::Bool => "bool",
        Type::U8 => "uint8_t",
        Type::S8 => "int8_t",
        Type::U16 => "uint16_t",
        Type::S16 => "int16_t",
        Type::U32 | Type::Char => "uint32_t",
        Type::S32 => "int32_t",
        Type::U64 => "uint64_t",
        Type::S64 => "int64_t",
        Type::F32 => "float",
        Type::F64 => "double",
        _ => unreachable!(),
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
        let payload = payload.as_ref().map(|t| prim(ctx.resolve, t));
        // Types with the same payload are the same Lean type.
        if out
            .iter()
            .any(|h| h.stream == stream && payload_lean(&h.payload) == lean)
        {
            continue;
        }
        out.push(Helper {
            name: name.clone(),
            stream,
            payload,
        });
    }
    Ok(out)
}

fn payload_lean(payload: &Option<Type>) -> &'static str {
    match payload {
        None => "Unit",
        Some(Type::Bool) => "Bool",
        Some(Type::U8) => "UInt8",
        Some(Type::S8) => "Int8",
        Some(Type::U16) => "UInt16",
        Some(Type::S16) => "Int16",
        Some(Type::U32) => "UInt32",
        Some(Type::S32) => "Int32",
        Some(Type::U64) => "UInt64",
        Some(Type::S64) => "Int64",
        Some(Type::F32) => "Float32",
        Some(Type::F64) => "Float",
        Some(Type::Char) => "Char",
        Some(_) => unreachable!(),
    }
}

fn kind_name(h: &Helper) -> &'static str {
    if h.stream { "Stream" } else { "Future" }
}

/// The Lean declarations of the types and operations on futures and streams,
/// or nothing if the world does not use any.
pub fn lean(ctx: &Ctx) -> Result<String> {
    let helpers = helpers(ctx)?;
    if helpers.is_empty() {
        return Ok(String::new());
    }
    let mut out = String::new();
    writeln!(out, "namespace {}\n", ctx.root)?;
    out.push_str(LEAN_PRELUDE);
    let mut taken = std::collections::HashSet::new();
    for h in helpers.iter() {
        let kind = kind_name(h);
        let alpha = payload_lean(&h.payload);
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
        if taken.insert(alpha) {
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

/// The C bridge for futures and streams, or nothing if the world does not use
/// any.
pub fn bridge(ctx: &Ctx) -> Result<String> {
    let helpers = helpers(ctx)?;
    if helpers.is_empty() {
        return Ok(String::new());
    }
    let snake = {
        use heck::ToSnakeCase;
        ctx.c.world_name().to_snake_case()
    };
    let mut out = String::new();
    write!(
        out,
        r#"
// Futures and streams
typedef struct {{ void *buf; size_t bytes; }} wl_slot;

static void wl_slot_finalize(void *p) {{
    wl_slot *s = p;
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
    s->buf = malloc(bytes ? bytes : 1);
    s->bytes = bytes;
    return lean_alloc_external(wl_slot_class(), s);
}}

static void *wl_slot_buf(lean_object *o) {{
    return ((wl_slot *) lean_get_external_data(o))->buf;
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
    for h in helpers.iter() {
        let n = &h.name;
        let (elem, size, to_boxed, from_boxed) = match &h.payload {
            None => (
                "uint8_t".to_string(),
                "0".to_string(),
                "lean_box(0)".to_string(),
                None,
            ),
            Some(ty) => {
                let c = c_type(ty);
                let repr = repr_of_prim(ty);
                (
                    c.to_string(),
                    format!("sizeof({c})"),
                    repr.box_expr(&format!("(({}) (((({c}*) buf)[i])))", repr.c_type())),
                    Some(from_boxed_stmt(ty, c, repr)),
                )
            }
        };
        let read_len = if h.stream { "n" } else { "1" };
        let buf_arg = if h.payload.is_some() {
            format!("({elem}*) wl_slot_buf(slot)")
        } else {
            "NULL".to_string()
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
            (true, false) => format!("{n}_write(w, (const {elem}*) wl_slot_buf(slot))"),
            (false, true) => format!("{n}_write(w, n)"),
            (true, true) => format!("{n}_write(w, (const {elem}*) wl_slot_buf(slot), n)"),
        };
        let write_len = if h.stream {
            "size_t n = lean_array_size(arr);"
        } else {
            "size_t n = 1;"
        };
        let from_loop = match &from_boxed {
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
    {elem} *buf = wl_slot_buf(slot);
{from_loop}    lean_dec(arr);
    uint32_t st = {write_call};
    return wl_pair(lean_box_uint32(st), slot);
}}

lean_object *lean_wit_async_{n}_take(b_lean_obj_arg slot, uint32_t count) {{
    {elem} *buf = wl_slot_buf(slot);
    {take_clamp}
    lean_object *r = lean_alloc_array(count, count);
    for (size_t i = 0; i < count; i++) {{
        lean_array_set_core(r, i, {to_boxed});
    }}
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
                    "size_t cap = ((wl_slot *) lean_get_external_data(slot))->bytes / {size};\n    if (count > cap) count = cap;"
                )
            } else {
                String::new()
            },
        )?;
    }
    Ok(out)
}

fn repr_of_prim(ty: &Type) -> Repr {
    match ty {
        Type::Bool | Type::U8 | Type::S8 => Repr::U8,
        Type::U16 | Type::S16 => Repr::U16,
        Type::U32 | Type::S32 | Type::Char => Repr::U32,
        Type::U64 | Type::S64 => Repr::U64,
        Type::F32 => Repr::F32,
        Type::F64 => Repr::F64,
        _ => unreachable!(),
    }
}

/// A statement storing the boxed Lean value `v` into `buf[i]`.
fn from_boxed_stmt(ty: &Type, c: &str, repr: Repr) -> String {
    let unboxed = repr.unbox_expr("v");
    if matches!(ty, Type::Bool) {
        format!("(({c}*) buf)[i] = ({unboxed}) != 0;")
    } else {
        format!("(({c}*) buf)[i] = ({c}) ({unboxed});")
    }
}
