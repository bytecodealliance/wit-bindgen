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

/// The C-level representation of a Lean value.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Repr {
    U8,
    U16,
    U32,
    U64,
    F32,
    F64,
    Obj,
}

impl Repr {
    pub fn c_type(self) -> &'static str {
        match self {
            Repr::U8 => "uint8_t",
            Repr::U16 => "uint16_t",
            Repr::U32 => "uint32_t",
            Repr::U64 => "uint64_t",
            Repr::F32 => "float",
            Repr::F64 => "double",
            Repr::Obj => "lean_object*",
        }
    }

    /// Size in bytes of a scalar stored in a constructor's scalar area.
    pub fn size(self) -> usize {
        match self {
            Repr::U8 => 1,
            Repr::U16 => 2,
            Repr::U32 | Repr::F32 => 4,
            Repr::U64 | Repr::F64 => 8,
            Repr::Obj => unreachable!("objects are not stored in the scalar area"),
        }
    }

    /// Suffix of the `lean_ctor_{get,set}_*` accessors for this scalar.
    pub fn ctor_suffix(self) -> &'static str {
        match self {
            Repr::U8 => "uint8",
            Repr::U16 => "uint16",
            Repr::U32 => "uint32",
            Repr::U64 => "uint64",
            Repr::F32 => "float32",
            Repr::F64 => "float",
            Repr::Obj => unreachable!(),
        }
    }

    /// Expression boxing the scalar `e` into a `lean_object*`.
    pub fn box_expr(self, e: &str) -> String {
        match self {
            Repr::U8 | Repr::U16 => format!("lean_box({e})"),
            Repr::U32 => format!("lean_box_uint32({e})"),
            Repr::U64 => format!("lean_box_uint64({e})"),
            Repr::F32 => format!("lean_box_float32({e})"),
            Repr::F64 => format!("lean_box_float({e})"),
            Repr::Obj => e.to_string(),
        }
    }

    /// Expression unboxing the `lean_object*` `e` into a scalar.
    pub fn unbox_expr(self, e: &str) -> String {
        match self {
            Repr::U8 => format!("((uint8_t) lean_unbox({e}))"),
            Repr::U16 => format!("((uint16_t) lean_unbox({e}))"),
            Repr::U32 => format!("lean_unbox_uint32({e})"),
            Repr::U64 => format!("lean_unbox_uint64({e})"),
            Repr::F32 => format!("lean_unbox_float32({e})"),
            Repr::F64 => format!("lean_unbox_float({e})"),
            Repr::Obj => e.to_string(),
        }
    }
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
        Type::ErrorContext => Kind::Unsupported("error-context"),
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

/// How Lean represents an inductive type whose constructors have no fields.
fn enum_repr(cases: usize) -> Repr {
    match cases {
        // A one-constructor type carries no information and is boxed.
        0 | 1 => Repr::Obj,
        2..=256 => Repr::U8,
        257..=65536 => Repr::U16,
        _ => Repr::U32,
    }
}

pub fn flags_repr(flags: &Flags) -> Repr {
    match flags.flags.len() {
        0..=8 => Repr::U8,
        9..=16 => Repr::U16,
        17..=32 => Repr::U32,
        _ => Repr::U64,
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
    match kind_of(resolve, ty) {
        Kind::Bool | Kind::U8 | Kind::S8 => Repr::U8,
        Kind::U16 | Kind::S16 => Repr::U16,
        Kind::U32 | Kind::S32 | Kind::Char => Repr::U32,
        Kind::U64 | Kind::S64 => Repr::U64,
        Kind::F32 => Repr::F32,
        Kind::F64 => Repr::F64,
        Kind::String
        | Kind::Option(_)
        | Kind::Result(_)
        | Kind::List(_)
        | Kind::FixedList(..)
        | Kind::Map(..) => Repr::Obj,
        Kind::Future | Kind::Stream => Repr::U32,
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
        Kind::Flags(f) => flags_repr(f),
        Kind::Enum(e) => enum_repr(e.cases.len()),
        Kind::Variant(v) => {
            if is_enum_like(v) {
                enum_repr(v.cases.len())
            } else if is_trivial_variant(v) {
                repr_of(resolve, v.cases[0].ty.as_ref().unwrap())
            } else {
                Repr::Obj
            }
        }
    }
}

/// Splits `fields` into the object fields (by index, in declaration order) and
/// the scalar fields with their byte offsets in the constructor's scalar area.
///
/// Lean orders scalars by decreasing size, keeping declaration order within a
/// size.
pub fn ctor_layout(reprs: &[Repr]) -> (Vec<usize>, Vec<(usize, usize)>, usize) {
    let objs = reprs
        .iter()
        .enumerate()
        .filter(|(_, r)| **r == Repr::Obj)
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    let mut scalars = Vec::new();
    let mut offset = 0;
    for size in [8, 4, 2, 1] {
        for (i, r) in reprs.iter().enumerate() {
            if *r != Repr::Obj && r.size() == size {
                scalars.push((i, offset));
                offset += size;
            }
        }
    }
    (objs, scalars, offset)
}
