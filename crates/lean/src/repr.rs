//! How Lean represents values at its C boundary.
//!
//! Lean compiles to C, and the shape of a value in C depends on its type:
//! scalars are unboxed, "trivial" structures (a single relevant field) are
//! erased to that field, enumerations become small integers and everything
//! else is a heap-allocated `lean_object*`. The Lean and C bridge layers both
//! derive their code from the rules in this module so they agree.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use wit_bindgen_core::wit_parser::*;

pub use crate::abi::{Primitive, Repr};

thread_local! {
    /// Resources defined by exported interfaces; their handles are
    /// represented by a Lean object rather than a handle number.
    static EXPORTED_RESOURCES: RefCell<HashSet<TypeId>> = RefCell::new(HashSet::new());
    /// Exported resources that are also imported.
    static BOTH_RESOURCES: RefCell<HashSet<TypeId>> = RefCell::new(HashSet::new());
    /// Whether the code being generated is for an export.
    static EXPORT_SIDE: Cell<bool> = const { Cell::new(false) };
}

pub fn set_exported_resources(resources: HashSet<TypeId>, both: HashSet<TypeId>) {
    EXPORTED_RESOURCES.with(|r| *r.borrow_mut() = resources);
    BOTH_RESOURCES.with(|r| *r.borrow_mut() = both);
}

/// Sets whether the code generated next is for exports or imports, which tells
/// the two sides of a resource that is both imported and exported apart.
pub fn set_export_side(export: bool) {
    EXPORT_SIDE.with(|s| s.set(export));
}

/// Whether `resource` is a resource of the world that is both imported and exported.
pub fn is_both_resource(resource: TypeId) -> bool {
    BOTH_RESOURCES.with(|r| r.borrow().contains(&resource))
}

/// Whether `resource` is represented by a Lean object, which is the case for
/// exported resources, on the export side if it is also imported.
pub fn is_exported_resource(resource: TypeId) -> bool {
    EXPORTED_RESOURCES.with(|r| r.borrow().contains(&resource))
        && (!is_both_resource(resource) || EXPORT_SIDE.with(|s| s.get()))
}

/// Follows aliases to the type definition of a resource.
pub fn dealias(resolve: &Resolve, mut id: TypeId) -> TypeId {
    while let TypeDefKind::Type(Type::Id(next)) = &resolve.types[id].kind {
        id = *next;
    }
    id
}

/// A type with `Type::Id` aliases resolved to the type they stand for.
pub enum Kind<'a> {
    Bool,
    U8,
    S8,
    U16,
    S16,
    U32,
    S32,
    U64,
    S64,
    F32,
    F64,
    Char,
    String,
    Record(&'a Record),
    Flags(&'a Flags),
    Enum(&'a Enum),
    Variant(&'a Variant),
    Tuple(&'a Tuple),
    Option(&'a Type),
    Result(&'a Result_),
    List(&'a Type),
    FixedList(&'a Type, u32),
    Map(&'a Type, &'a Type),
    /// An owned handle to the (dealiased) resource.
    Own(TypeId),
    /// A borrowed handle to the (dealiased) resource.
    Borrow(TypeId),
    /// The reader end of a future.
    Future,
    /// The reader end of a stream.
    Stream,
    /// A handle to an error-context.
    ErrorContext,
    Unsupported(&'static str),
}

pub fn kind_of<'a>(resolve: &'a Resolve, ty: &Type) -> Kind<'a> {
    match ty {
        Type::Bool => Kind::Bool,
        Type::U8 => Kind::U8,
        Type::S8 => Kind::S8,
        Type::U16 => Kind::U16,
        Type::S16 => Kind::S16,
        Type::U32 => Kind::U32,
        Type::S32 => Kind::S32,
        Type::U64 => Kind::U64,
        Type::S64 => Kind::S64,
        Type::F32 => Kind::F32,
        Type::F64 => Kind::F64,
        Type::Char => Kind::Char,
        Type::String => Kind::String,
        Type::ErrorContext => Kind::ErrorContext,
        Type::Id(id) => match &resolve.types[*id].kind {
            TypeDefKind::Type(t) => kind_of(resolve, t),
            TypeDefKind::Record(r) => Kind::Record(r),
            TypeDefKind::Flags(f) => Kind::Flags(f),
            TypeDefKind::Enum(e) => Kind::Enum(e),
            TypeDefKind::Variant(v) => Kind::Variant(v),
            TypeDefKind::Tuple(t) => Kind::Tuple(t),
            TypeDefKind::Option(t) => Kind::Option(t),
            TypeDefKind::Result(r) => Kind::Result(r),
            TypeDefKind::List(t) => Kind::List(t),
            TypeDefKind::Handle(Handle::Own(r)) => Kind::Own(dealias(resolve, *r)),
            TypeDefKind::Handle(Handle::Borrow(r)) => Kind::Borrow(dealias(resolve, *r)),
            TypeDefKind::Resource => Kind::Unsupported("resources"),
            TypeDefKind::Future(_) => Kind::Future,
            TypeDefKind::Stream(_) => Kind::Stream,
            TypeDefKind::Map(k, v) => Kind::Map(k, v),
            TypeDefKind::FixedLengthList(t, n) => Kind::FixedList(t, *n),
            TypeDefKind::Unknown => unreachable!(),
        },
    }
}

impl Kind<'_> {
    pub fn primitive(&self) -> Option<Primitive> {
        Some(match self {
            Kind::Bool => Primitive::Bool,
            Kind::U8 => Primitive::U8,
            Kind::S8 => Primitive::S8,
            Kind::U16 => Primitive::U16,
            Kind::S16 => Primitive::S16,
            Kind::U32 => Primitive::U32,
            Kind::S32 => Primitive::S32,
            Kind::U64 => Primitive::U64,
            Kind::S64 => Primitive::S64,
            Kind::F32 => Primitive::F32,
            Kind::F64 => Primitive::F64,
            Kind::Char => Primitive::Char,
            _ => return None,
        })
    }
}

/// If `variant` is a one-constructor type with a payload, Lean erases the
/// constructor and represents the value as the payload itself.
pub fn is_trivial_variant(variant: &Variant) -> bool {
    variant.cases.len() == 1 && variant.cases[0].ty.is_some()
}

pub fn is_enum_like(variant: &Variant) -> bool {
    variant.cases.iter().all(|c| c.ty.is_none())
}

pub fn repr_of(resolve: &Resolve, ty: &Type) -> Repr {
    let kind = kind_of(resolve, ty);
    if let Some(primitive) = kind.primitive() {
        return primitive.repr();
    }
    match kind {
        Kind::Bool
        | Kind::U8
        | Kind::S8
        | Kind::U16
        | Kind::S16
        | Kind::U32
        | Kind::S32
        | Kind::U64
        | Kind::S64
        | Kind::F32
        | Kind::F64
        | Kind::Char => unreachable!("primitives are handled above"),
        Kind::String
        | Kind::Option(_)
        | Kind::Result(_)
        | Kind::List(_)
        | Kind::FixedList(..)
        | Kind::Map(..) => Repr::Obj,
        Kind::Future | Kind::Stream | Kind::ErrorContext => Repr::U32,
        Kind::Unsupported(_) => Repr::Obj,
        Kind::Own(r) | Kind::Borrow(r) => {
            if is_exported_resource(r) {
                Repr::Obj
            } else {
                Repr::U32
            }
        }
        Kind::Record(r) => match r.fields.as_slice() {
            [only] => repr_of(resolve, &only.ty),
            _ => Repr::Obj,
        },
        Kind::Tuple(t) => match t.types.as_slice() {
            [only] => repr_of(resolve, only),
            _ => Repr::Obj,
        },
        Kind::Flags(f) => Repr::flags(f.flags.len()),
        Kind::Enum(e) => Repr::enumeration(e.cases.len()),
        Kind::Variant(v) => {
            if is_enum_like(v) {
                Repr::enumeration(v.cases.len())
            } else if is_trivial_variant(v) {
                repr_of(resolve, v.cases[0].ty.as_ref().unwrap())
            } else {
                Repr::Obj
            }
        }
    }
}
