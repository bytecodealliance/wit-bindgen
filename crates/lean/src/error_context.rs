//! Error-contexts, declared when the world uses them.
//!
//! An `ErrorContext` is a handle owned by the Lean code holding it. Receiving one,
//! as an export parameter or an import result, gives a new handle; passing one to
//! an import or returning one from an export copies it, so the sender keeps its
//! own handle. Each handle must be dropped explicitly.

use crate::Ctx;
use heck::ToSnakeCase;
use wit_bindgen_core::wit_parser::*;

fn used(ctx: &Ctx) -> bool {
    let is = |ty: &Type| matches!(ty, Type::ErrorContext);
    let funcs = ctx.funcs();
    let in_funcs = funcs
        .iter()
        .any(|f| f.func.params.iter().any(|p| is(&p.ty)) || f.func.result.as_ref().is_some_and(is));
    let mut live = LiveTypes::default();
    live.add_world(ctx.resolve, ctx.world);
    in_funcs
        || live.iter().any(|id| match &ctx.resolve.types[id].kind {
            TypeDefKind::Type(t)
            | TypeDefKind::Option(t)
            | TypeDefKind::List(t)
            | TypeDefKind::FixedLengthList(t, _)
            | TypeDefKind::Future(Some(t))
            | TypeDefKind::Stream(Some(t)) => is(t),
            TypeDefKind::Record(r) => r.fields.iter().any(|f| is(&f.ty)),
            TypeDefKind::Tuple(t) => t.types.iter().any(is),
            TypeDefKind::Variant(v) => v.cases.iter().any(|c| c.ty.as_ref().is_some_and(is)),
            TypeDefKind::Result(r) => r.ok.iter().chain(r.err.iter()).any(is),
            TypeDefKind::Map(k, v) => is(k) || is(v),
            _ => false,
        })
}

/// The Lean type and operations.
pub fn lean_decls(ctx: &Ctx) -> String {
    if !used(ctx) {
        return String::new();
    }
    format!(
        r#"namespace {root}

/-- A handle to an error-context. Each handle received from a call is new and owned by
    the receiver. Passing one to an import or returning one from an export copies it,
    and the sender keeps its handle. Call `drop` when done with a handle. -/
structure ErrorContext where
  handle : UInt32
  deriving Inhabited, BEq, Repr

namespace ErrorContext
/-- Creates an error-context with a debug message. -/
@[extern "lean_wit_error_context_new"] opaque new (message : @& String) : BaseIO ErrorContext
/-- The debug message, which the host may have changed or left empty. -/
@[extern "lean_wit_error_context_debug_message"] opaque debugMessage (e : ErrorContext) : BaseIO String
/-- Drops this handle. -/
@[extern "lean_wit_error_context_drop"] opaque drop (e : ErrorContext) : BaseIO Unit
end ErrorContext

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
    format!(
        r#"
// Error-contexts
uint32_t lean_wit_error_context_new(b_lean_obj_arg message) {{
    {snake}_string_t s = {{(uint8_t *) lean_string_cstr(message), lean_string_size(message) - 1}};
    return {snake}_error_context_new(&s);
}}

lean_object *lean_wit_error_context_debug_message(uint32_t handle) {{
    {snake}_string_t s;
    {snake}_error_context_debug_message(handle, &s);
    lean_object *o = lean_mk_string_from_bytes((const char *) s.ptr, s.len);
    {snake}_string_free(&s);
    return o;
}}

lean_object *lean_wit_error_context_drop(uint32_t handle) {{
    {snake}_error_context_drop(handle);
    return lean_box(0);
}}
"#
    )
}
