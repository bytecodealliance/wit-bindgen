//! Scalar, constructor and sequence operations shared by emission and proof certificates.
//! The C spelling of runtime operations remains part of the trusted emitter.

use anyhow::{Result, bail, ensure};
use std::fmt::Write;
use wit_bindgen_core::wit_parser::Int;

/// `LeanMaxCtorTag` of lean.h: the largest tag of a constructor with fields.
const LEAN_MAX_CTOR_TAG: usize = 243;
/// Lean's compiler rejects constructors with more scalar bytes than this.
const LEAN_MAX_CTOR_SCALARS_SIZE: usize = 1023;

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
            Self::U8 => "uint8_t",
            Self::U16 => "uint16_t",
            Self::U32 => "uint32_t",
            Self::U64 => "uint64_t",
            Self::F32 => "float",
            Self::F64 => "double",
            Self::Obj => "lean_object*",
        }
    }

    pub fn size(self) -> usize {
        match self {
            Self::U8 => 1,
            Self::U16 => 2,
            Self::U32 | Self::F32 => 4,
            Self::U64 | Self::F64 => 8,
            Self::Obj => unreachable!("objects are not stored in the scalar area"),
        }
    }

    fn ctor_suffix(self) -> &'static str {
        match self {
            Self::U8 => "uint8",
            Self::U16 => "uint16",
            Self::U32 => "uint32",
            Self::U64 => "uint64",
            Self::F32 => "float32",
            Self::F64 => "float",
            Self::Obj => unreachable!(),
        }
    }

    pub fn box_expr(self, value: &str) -> String {
        match self {
            Self::U8 | Self::U16 => format!("lean_box({value})"),
            Self::U32 => format!("lean_box_uint32({value})"),
            Self::U64 => format!("lean_box_uint64({value})"),
            Self::F32 => format!("lean_box_float32({value})"),
            Self::F64 => format!("lean_box_float({value})"),
            Self::Obj => value.to_string(),
        }
    }

    pub fn unbox_expr(self, value: &str) -> String {
        match self {
            Self::U8 => format!("((uint8_t) lean_unbox({value}))"),
            Self::U16 => format!("((uint16_t) lean_unbox({value}))"),
            Self::U32 => format!("lean_unbox_uint32({value})"),
            Self::U64 => format!("lean_unbox_uint64({value})"),
            Self::F32 => format!("lean_unbox_float32({value})"),
            Self::F64 => format!("lean_unbox_float({value})"),
            Self::Obj => value.to_string(),
        }
    }

    /// Lean's representation of an inductive type with `cases` constructors without fields.
    pub fn enumeration(cases: usize) -> Repr {
        match cases {
            0 | 1 => Self::Obj,
            2..=255 => Self::U8,
            256..=65535 => Self::U16,
            _ => Self::U32,
        }
    }

    /// The integer holding `count` flags in the Lean structure generated for them.
    pub fn flags(count: usize) -> Repr {
        match count {
            0..=8 => Self::U8,
            9..=16 => Self::U16,
            17..=32 => Self::U32,
            _ => Self::U64,
        }
    }

    fn int(int: Int) -> Repr {
        match int {
            Int::U8 => Self::U8,
            Int::U16 => Self::U16,
            Int::U32 => Self::U32,
            Int::U64 => Self::U64,
        }
    }

    fn model_name(self) -> &'static str {
        match self {
            Self::U8 => ".u8",
            Self::U16 => ".u16",
            Self::U32 => ".u32",
            Self::U64 => ".u64",
            Self::F32 => ".f32",
            Self::F64 => ".f64",
            Self::Obj => ".obj",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Primitive {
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
}

impl Primitive {
    const ALL: [Primitive; 12] = [
        Self::Bool,
        Self::U8,
        Self::S8,
        Self::U16,
        Self::S16,
        Self::U32,
        Self::S32,
        Self::U64,
        Self::S64,
        Self::F32,
        Self::F64,
        Self::Char,
    ];

    pub fn repr(self) -> Repr {
        match self {
            Self::Bool | Self::U8 | Self::S8 => Repr::U8,
            Self::U16 | Self::S16 => Repr::U16,
            Self::U32 | Self::S32 | Self::Char => Repr::U32,
            Self::U64 | Self::S64 => Repr::U64,
            Self::F32 => Repr::F32,
            Self::F64 => Repr::F64,
        }
    }

    /// The Lean value of the C value `lv`.
    pub fn to_lean(self, lv: &str) -> String {
        match self {
            Self::F32 | Self::F64 => format!("({lv})"),
            _ => format!("(({}) ({lv}))", self.repr().c_type()),
        }
    }

    /// A statement storing the Lean value `lean` in the C lvalue `dst` of type `ctype`.
    pub fn from_lean(self, lean: &str, dst: &str, ctype: &str) -> String {
        match self {
            Self::Bool => format!("{dst} = (({lean}) != 0);"),
            _ => format!("{dst} = ({ctype}) ({lean});"),
        }
    }

    fn model_name(self) -> &'static str {
        match self {
            Self::Bool => ".bool",
            Self::U8 => ".u8",
            Self::S8 => ".s8",
            Self::U16 => ".u16",
            Self::S16 => ".s16",
            Self::U32 => ".u32",
            Self::S32 => ".s32",
            Self::U64 => ".u64",
            Self::S64 => ".s64",
            Self::F32 => ".f32",
            Self::F64 => ".f64",
            Self::Char => ".char",
        }
    }
}

/// Integer conversions between a C type and the Lean representation of flags
/// or of the discriminant of an enum.
#[derive(Clone, PartialEq, Eq)]
pub struct IntPlan {
    pub lean: Repr,
    c: Repr,
}

impl IntPlan {
    pub fn to_lean(&self, lv: &str) -> String {
        format!("(({}) ({lv}))", self.lean.c_type())
    }

    pub fn from_lean(&self, lean: &str, dst: &str) -> String {
        format!("{dst} = ({}) ({lean});", self.c.c_type())
    }
}

#[derive(Clone, PartialEq, Eq)]
struct FlagsPlan {
    count: usize,
    lean: Repr,
    c: Repr,
}

#[derive(Clone, PartialEq, Eq)]
struct TagPlan {
    cases: usize,
    payloads: Vec<usize>,
    lean: Repr,
    c: Repr,
}

#[derive(Clone, PartialEq, Eq)]
pub struct FieldAccess {
    pub index: usize,
    repr: Repr,
    offset: usize,
    objects: usize,
}

impl FieldAccess {
    fn c_offset(&self) -> String {
        if self.repr == Repr::Obj || self.objects == 0 {
            self.offset.to_string()
        } else {
            format!("sizeof(void*)*{} + {}", self.objects, self.offset)
        }
    }

    pub fn store(&self, object: &str, value: &str) -> String {
        let suffix = if self.repr == Repr::Obj {
            String::new()
        } else {
            format!("_{}", self.repr.ctor_suffix())
        };
        format!(
            "lean_ctor_set{suffix}({object}, {}, {value});",
            self.c_offset()
        )
    }

    pub fn load(&self, object: &str) -> String {
        let suffix = if self.repr == Repr::Obj {
            String::new()
        } else {
            format!("_{}", self.repr.ctor_suffix())
        };
        format!("lean_ctor_get{suffix}({object}, {})", self.c_offset())
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct RecordPlan {
    fields: Vec<Repr>,
    objects: usize,
    pub accesses: Vec<FieldAccess>,
    scalar_bytes: usize,
}

impl RecordPlan {
    /// Allocates a constructor with tag `tag`, which `Certificates::tag_plan`
    /// has checked for the cases of variants.
    pub fn allocate(&self, tag: usize) -> String {
        assert!(tag <= LEAN_MAX_CTOR_TAG, "constructor tag {tag} is too big");
        format!(
            "lean_alloc_ctor({tag}, {}, {})",
            self.objects, self.scalar_bytes
        )
    }

    fn new(fields: &[Repr]) -> Result<Self> {
        let objects = fields
            .iter()
            .enumerate()
            .filter_map(|(i, r)| (*r == Repr::Obj).then_some(i))
            .collect::<Vec<_>>();
        ensure!(
            objects.len() <= 255,
            "Lean bridge record has {} object fields; constructor spill objects are not supported (maximum 255)",
            objects.len()
        );
        let mut accesses = objects
            .iter()
            .enumerate()
            .map(|(slot, index)| FieldAccess {
                index: *index,
                repr: Repr::Obj,
                offset: slot,
                objects: objects.len(),
            })
            .collect::<Vec<_>>();
        let mut offset = 0;
        for size in [8, 4, 2, 1] {
            for (index, repr) in fields.iter().copied().enumerate() {
                if repr != Repr::Obj && repr.size() == size {
                    accesses.push(FieldAccess {
                        index,
                        repr,
                        offset,
                        objects: objects.len(),
                    });
                    offset += size;
                }
            }
        }
        ensure!(
            offset <= LEAN_MAX_CTOR_SCALARS_SIZE,
            "Lean bridge record has {offset} bytes of scalar fields; Lean supports at most {LEAN_MAX_CTOR_SCALARS_SIZE}"
        );
        Ok(Self {
            fields: fields.to_vec(),
            objects: objects.len(),
            accesses,
            scalar_bytes: offset,
        })
    }

    fn certificate(&self, index: usize, out: &mut String) -> Result<()> {
        let order = self.accesses.iter().map(|f| f.index).collect::<Vec<_>>();
        let mut inverse = vec![0; order.len()];
        for (physical, source) in order.iter().enumerate() {
            inverse[*source] = physical;
        }
        let offsets = self.accesses.iter().map(|f| f.offset).collect::<Vec<_>>();
        let accessors = self
            .accesses
            .iter()
            .map(|f| f.repr.model_name())
            .collect::<Vec<_>>()
            .join(", ");
        let numbers = |values: &[usize]| {
            values
                .iter()
                .map(|value| {
                    assert!(*value < 1 << 16, "certificate tables hold 16-bit entries");
                    value.to_string()
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        let fields = self
            .fields
            .iter()
            .map(|r| r.model_name())
            .collect::<Vec<_>>()
            .join(", ");
        writeln!(
            out,
            "\ndef plan{index} : RecordPlan {} where
  fields := Table.repr (Table.ofList ([{fields}].map Repr.index))
  order := Table.fin (Table.ofList [{}])
  inverse := Table.fin (Table.ofList [{}])
  offsets := Table.get (Table.ofList [{}])
  accessors := Table.repr (Table.ofList ([{accessors}].map Repr.index))
  objects := {}
  scalarBytes := {}

theorem plan{index}_valid : plan{index}.Valid :=
  plan{index}.valid_of_checked (by decide +kernel)

example (memory : Memory α) (values : plan{index}.Values α) :
    plan{index}.load (plan{index}.store memory values) = values :=
  plan{index}.load_store plan{index}_valid memory values

example (memory : Memory α) (values : plan{index}.SourceValues α) :
    (Codec.record plan{index} plan{index}_valid memory).lift
      ((Codec.record plan{index} plan{index}_valid memory).lower values) = values :=
  (Codec.record plan{index} plan{index}_valid memory).roundtrip values

example (value : Fin {} → α) :
    plan{index}.lift (plan{index}.lower value) = value :=
  plan{index}.lift_lower plan{index}_valid value

example (value : Fin {} → α) :
    plan{index}.lower (plan{index}.lift value) = value :=
  plan{index}.lower_lift plan{index}_valid value

example (word : Nat) (i : Fin {n}) :
    (plan{index}.physical word i).1 + (plan{index}.physical word i).2 ≤
      word * {objects} + {scalar_bytes} :=
  plan{index}.physical_bounds plan{index}_valid word i

example (word : Nat) (i j : Fin {n}) (different : i ≠ j) :
    (plan{index}.physical word i).1 + (plan{index}.physical word i).2 ≤
      (plan{index}.physical word j).1 ∨
    (plan{index}.physical word j).1 + (plan{index}.physical word j).2 ≤
      (plan{index}.physical word i).1 :=
  plan{index}.physical_disjoint plan{index}_valid word i j different",
            self.fields.len(),
            numbers(&order),
            numbers(&inverse),
            numbers(&offsets),
            self.objects,
            self.scalar_bytes,
            self.fields.len(),
            self.fields.len(),
            n = self.fields.len(),
            objects = self.objects,
            scalar_bytes = self.scalar_bytes,
        )?;
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SequenceKind {
    Bytes,
    List,
    Fixed(u32),
    Map,
}

#[derive(Clone, PartialEq, Eq)]
pub struct SequencePlan {
    kind: SequenceKind,
    element: Repr,
}

impl SequencePlan {
    pub fn is_bytes(&self) -> bool {
        self.kind == SequenceKind::Bytes
    }

    pub fn length(&self, dynamic: &str) -> String {
        match self.kind {
            SequenceKind::Fixed(n) => n.to_string(),
            _ => dynamic.into(),
        }
    }

    pub fn allocate(&self, length: &str) -> String {
        if self.is_bytes() {
            format!("lean_alloc_sarray(1, {length}, {length})")
        } else {
            format!("lean_alloc_array({length}, {length})")
        }
    }

    pub fn size(&self, object: &str) -> String {
        if self.is_bytes() {
            format!("lean_sarray_size({object})")
        } else {
            format!("lean_array_size({object})")
        }
    }

    pub fn store(&self, object: &str, index: &str, value: &str) -> String {
        if self.is_bytes() {
            format!("lean_sarray_cptr({object})[{index}] = {value};")
        } else {
            format!("lean_array_set_core({object}, {index}, {value});")
        }
    }

    pub fn load(&self, object: &str, index: &str) -> String {
        if self.is_bytes() {
            format!("lean_sarray_cptr({object})[{index}]")
        } else {
            format!("lean_array_get_core({object}, {index})")
        }
    }

    pub fn box_expr(&self, value: &str) -> String {
        if self.is_bytes() {
            value.into()
        } else {
            self.element.box_expr(value)
        }
    }

    pub fn unbox_expr(&self, value: &str) -> String {
        if self.is_bytes() {
            value.into()
        } else {
            self.element.unbox_expr(value)
        }
    }

    fn certificate(&self, index: usize, out: &mut String) -> Result<()> {
        let kind = match self.kind {
            SequenceKind::Bytes => ".bytes".to_string(),
            SequenceKind::List => ".list".to_string(),
            SequenceKind::Fixed(n) => format!(".fixed {n}"),
            SequenceKind::Map => ".map".to_string(),
        };
        let storage = if self.is_bytes() {
            ".bytes"
        } else {
            ".objects"
        };
        writeln!(
            out,
            "\ndef sequence{index} : SequencePlan where
  kind := {kind}
  element := {}
  storage := {storage}

theorem sequence{index}_valid : sequence{index}.Valid := by decide +kernel

example (size : Nat) (memory : Memory α)
    (values : (i : Fin (sequence{index}.length size)) → (sequence{index}.access i).Value α) :
    sequence{index}.load size (sequence{index}.store size memory values) = values :=
  sequence{index}.load_store size memory values",
            self.element.model_name()
        )?;
        Ok(())
    }
}

impl FlagsPlan {
    fn certificate(&self, index: usize, out: &mut String) -> Result<()> {
        writeln!(
            out,
            "\ndef flags{index} : FlagsPlan := ⟨{}, {}, {}⟩

theorem flags{index}_valid : flags{index}.Valid := by decide

example (set : Fin flags{index}.count → Bool) : flags{index}.lift (flags{index}.lower set) = set :=
  flags{index}.lift_lower flags{index}_valid set",
            self.count,
            self.lean.model_name(),
            self.c.model_name(),
        )?;
        Ok(())
    }
}

impl TagPlan {
    fn certificate(&self, index: usize, out: &mut String) -> Result<()> {
        let payloads = self
            .payloads
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        writeln!(
            out,
            "\ndef tags{index} : TagPlan := ⟨{}, [{payloads}], {}, {}⟩

theorem tags{index}_valid : tags{index}.Valid := by decide +kernel

example (tag : Nat) (lt : tag < tags{index}.cases) :
    tag < 2 ^ (8 * tags{index}.c.bytes) ∧ (tags{index}.lean ≠ .obj → tag < 2 ^ (8 * tags{index}.lean.bytes)) :=
  tags{index}.tag_fits tags{index}_valid tag lt",
            self.cases,
            self.lean.model_name(),
            self.c.model_name(),
        )?;
        Ok(())
    }
}

#[derive(Default)]
pub struct Certificates {
    records: Vec<RecordPlan>,
    sequences: Vec<SequencePlan>,
    flags: Vec<FlagsPlan>,
    tags: Vec<TagPlan>,
}

impl Certificates {
    /// Conversions for `count` flags held in the C integer `c`.
    pub fn flags_plan(&mut self, count: usize, c: Int) -> IntPlan {
        let plan = FlagsPlan {
            count,
            lean: Repr::flags(count),
            c: Repr::int(c),
        };
        let int = IntPlan {
            lean: plan.lean,
            c: plan.c,
        };
        if !self.flags.contains(&plan) {
            self.flags.push(plan);
        }
        int
    }

    /// Checks the tags of an enum or variant of `cases` cases with C discriminant
    /// `c`, of which the cases at the indices `payloads` have fields. Returns
    /// the conversions of the discriminant if Lean represents it unboxed.
    pub fn tag_plan(&mut self, cases: usize, payloads: Vec<usize>, c: Int) -> Result<IntPlan> {
        if let Some(i) = payloads.iter().find(|i| **i > LEAN_MAX_CTOR_TAG) {
            bail!(
                "Lean bridge variant case {i} has a payload; Lean supports payloads only in the first {} cases",
                LEAN_MAX_CTOR_TAG + 1
            );
        }
        let lean = if payloads.is_empty() {
            Repr::enumeration(cases)
        } else {
            Repr::Obj
        };
        let plan = TagPlan {
            cases,
            payloads,
            lean,
            c: Repr::int(c),
        };
        let int = IntPlan { lean, c: plan.c };
        if !self.tags.contains(&plan) {
            self.tags.push(plan);
        }
        Ok(int)
    }

    pub fn record_plan(&mut self, fields: &[Repr]) -> Result<RecordPlan> {
        let plan = RecordPlan::new(fields)?;
        if !self.records.contains(&plan) {
            self.records.push(plan.clone());
        }
        Ok(plan)
    }

    pub fn sequence_plan(&mut self, kind: SequenceKind, element: Repr) -> SequencePlan {
        let plan = SequencePlan { kind, element };
        if !self.sequences.contains(&plan) {
            self.sequences.push(plan.clone());
        }
        plan
    }

    pub fn emit(&self) -> Result<String> {
        let mut out = include_str!("abi/Model.lean").to_string();
        out.push_str("\nnamespace WitBridgeABI.Generated\n\nset_option maxRecDepth 4096\n");
        for repr in [
            Repr::U8,
            Repr::U16,
            Repr::U32,
            Repr::U64,
            Repr::F32,
            Repr::F64,
        ] {
            writeln!(
                out,
                "example : Repr.bytes {} = {} := by decide",
                repr.model_name(),
                repr.size()
            )?;
        }
        let primitives = Primitive::ALL
            .iter()
            .map(|p| format!("({}, {})", p.model_name(), p.repr().model_name()))
            .collect::<Vec<_>>()
            .join(", ");
        writeln!(
            out,
            "\ndef primitives : List (Primitive × Repr) := [{primitives}]

theorem primitives_valid : ∀ entry ∈ primitives, entry.1.Matches entry.2 := by decide"
        )?;
        for (index, flags) in self.flags.iter().enumerate() {
            flags.certificate(index, &mut out)?;
        }
        for (index, tags) in self.tags.iter().enumerate() {
            tags.certificate(index, &mut out)?;
        }
        for (index, record) in self.records.iter().enumerate() {
            record.certificate(index, &mut out)?;
        }
        for (index, sequence) in self.sequences.iter().enumerate() {
            sequence.certificate(index, &mut out)?;
        }
        out.push_str("\nend WitBridgeABI.Generated\n");
        Ok(out)
    }
}
