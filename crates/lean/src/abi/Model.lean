namespace WitBridgeABI

inductive Repr where
  | u8 | u16 | u32 | u64 | f32 | f64 | obj
  deriving DecidableEq

def Repr.bytes : Repr → Nat
  | .u8 => 1
  | .u16 => 2
  | .u32 | .f32 => 4
  | .u64 | .f64 => 8
  | .obj => 0

inductive WordSize where
  | wasm32 | native64
  deriving DecidableEq

def Repr.immediate (word : WordSize) : Repr → Bool
  | .u8 | .u16 => true
  | .u32 => word == .native64
  | _ => false

/-- Float payloads are bit patterns, not mathematical real numbers. -/
abbrev Scalar (r : Repr) := BitVec (8 * r.bytes)

inductive Boxed (r : Repr) where
  | immediate (tagged : Nat)
  | allocated (payload : Scalar r)

def box (word : WordSize) (r : Repr) (value : Scalar r) : Boxed r :=
  if r.immediate word then .immediate (2 * value.toNat + 1) else .allocated value

def unbox (r : Repr) : Boxed r → Scalar r
  | .immediate tagged => BitVec.ofNat _ (tagged / 2)
  | .allocated payload => payload

theorem unbox_box (word : WordSize) (r : Repr) (value : Scalar r) :
    unbox r (box word r value) = value := by
  unfold box
  split
  · simp [unbox, Nat.add_div, Nat.mul_div_right]
  · rfl

theorem box_unbox (word : WordSize) (r : Repr) (value : Boxed r)
    (valid : ∃ source, box word r source = value) :
    box word r (unbox r value) = value := by
  obtain ⟨source, rfl⟩ := valid
  rw [unbox_box]

def WordSize.bits : WordSize → Nat
  | .wasm32 => 32
  | .native64 => 64

theorem immediate_fits (word : WordSize) (r : Repr) (value : Scalar r)
    (immediate : r.immediate word = true) :
    2 * value.toNat + 1 < 2 ^ word.bits := by
  have bound := value.isLt
  cases word <;> cases r <;>
    simp [Repr.immediate, Repr.bytes, WordSize.bits] at * <;> omega

/-- Object references are opaque; scalar storage is byte-addressed. -/
structure Memory (α : Type) where
  objects : Nat → α
  bytes : Nat → UInt8

inductive Access where
  | object (slot : Nat)
  | scalar (offset width : Nat)
  deriving DecidableEq

def Access.Value (α : Type) : Access → Type
  | .object _ => α
  | .scalar _ width => Fin width → UInt8

def Access.Disjoint : Access → Access → Prop
  | .object a, .object b => a ≠ b
  | .scalar a aw, .scalar b bw => a + aw ≤ b ∨ b + bw ≤ a
  | _, _ => True

def Access.InBounds (objects bytes : Nat) : Access → Prop
  | .object slot => slot < objects
  | .scalar offset width => offset + width ≤ bytes

instance (objects bytes : Nat) (a : Access) : Decidable (a.InBounds objects bytes) := by
  cases a <;> unfold Access.InBounds <;> exact inferInstance

instance (a b : Access) : Decidable (a.Disjoint b) := by
  cases a <;> cases b <;> unfold Access.Disjoint <;> exact inferInstance

def Access.read (a : Access) (memory : Memory α) : a.Value α :=
  match a with
  | .object slot => memory.objects slot
  | .scalar offset _ => fun i => memory.bytes (offset + i.val)

def Access.write (a : Access) (memory : Memory α) (value : a.Value α) : Memory α :=
  match a with
  | .object slot => { memory with objects := fun i => if i = slot then value else memory.objects i }
  | .scalar offset width =>
    { memory with
      bytes := fun i =>
        if h : offset ≤ i ∧ i < offset + width then
          value ⟨i - offset, by omega⟩
        else memory.bytes i }

theorem Access.read_write (a : Access) (memory : Memory α) (value : a.Value α) :
    a.read (a.write memory value) = value := by
  cases a with
  | object slot => simp [read, write]
  | scalar offset width =>
    funext i
    simp [read, write, i.isLt]

theorem Access.read_write_disjoint (a b : Access) (separate : a.Disjoint b)
    (memory : Memory α) (value : b.Value α) :
    a.read (b.write memory value) = a.read memory := by
  cases a with
  | object a =>
    cases b with
    | object b =>
      exact ite_eq_right (show a ≠ b from separate)
    | scalar b bw => rfl
  | scalar a aw =>
    cases b with
    | object b => rfl
    | scalar b bw =>
      funext i
      have outside : ¬ (b ≤ a + i.val ∧ a + i.val < b + bw) := by
        have := i.isLt
        simp only [Disjoint] at separate
        omega
      simp [read, write, outside]

structure Write (α : Type) where
  access : Access
  value : access.Value α

def execute (memory : Memory α) (writes : List (Write α)) : Memory α :=
  writes.foldl (fun m w => w.access.write m w.value) memory

theorem execute_frame (a : Access) (memory : Memory α) (writes : List (Write α))
    (separate : ∀ w ∈ writes, a.Disjoint w.access) :
    a.read (execute memory writes) = a.read memory := by
  induction writes generalizing memory with
  | nil => rfl
  | cons w rest ih =>
    simp only [execute, List.foldl_cons]
    rw [show rest.foldl _ _ = execute (w.access.write memory w.value) rest from rfl,
      ih _ (fun x hx => separate x (by simp [hx])),
      a.read_write_disjoint w.access (separate w (by simp))]

theorem execute_read (memory : Memory α) (writes : List (Write α))
    (separate : writes.Pairwise (fun a b => a.access.Disjoint b.access))
    (w : Write α) (member : w ∈ writes) :
    w.access.read (execute memory writes) = w.value := by
  induction writes generalizing memory with
  | nil => simp at member
  | cons head rest ih =>
    rw [List.pairwise_cons] at separate
    simp only [List.mem_cons] at member
    rcases member with rfl | member
    · change w.access.read (execute (w.access.write memory w.value) rest) = _
      rw [execute_frame _ _ _ separate.1, Access.read_write]
    · exact ih _ separate.2 member

/-- A physical field order and scalar offsets, supplied by the Rust emitter.
    Object offsets are slot indices; scalar offsets are relative to the scalar area. -/
structure RecordPlan (n : Nat) where
  fields : Fin n → Repr
  order : Fin n → Fin n
  inverse : Fin n → Fin n
  offsets : Fin n → Nat
  accessors : Fin n → Repr
  objects : Nat
  scalarBytes : Nat

/-- 16-bit entries packed into one natural number. Certificates use tables instead of
    list or vector literals: the kernel's GMP-backed `Nat` operations make each lookup
    cheap, whereas indexing a literal makes large certificates slow and memory-hungry. -/
@[irreducible] def Table.ofList : List Nat → Nat
  | [] => 0
  | x :: xs => x + (Table.ofList xs <<< 16)

def Table.get (t : Nat) (i : Fin n) : Nat :=
  (t >>> (16 * i.val)) % 65536

def Table.fin (t : Nat) (i : Fin n) : Fin n :=
  ⟨Table.get t i % n, Nat.mod_lt _ (Nat.lt_of_le_of_lt (Nat.zero_le _) i.isLt)⟩

def Repr.index : Repr → Nat
  | .u8 => 0 | .u16 => 1 | .u32 => 2 | .u64 => 3 | .f32 => 4 | .f64 => 5 | .obj => 6

def Repr.ofIndex : Nat → Repr
  | 0 => .u8 | 1 => .u16 | 2 => .u32 | 3 => .u64 | 4 => .f32 | 5 => .f64 | _ => .obj

def Table.repr (t : Nat) (i : Fin n) : Repr :=
  Repr.ofIndex (Table.get t i)

def RecordPlan.access (p : RecordPlan n) (i : Fin n) : Access :=
  if p.accessors i = .obj then .object (p.offsets i)
  else .scalar (p.offsets i) (p.accessors i).bytes

/-- `lean_alloc_ctor` requires a tag of at most `LeanMaxCtorTag` (lean.h). -/
def leanMaxCtorTag : Nat := 243

/-- Lean's compiler rejects constructors with more scalar bytes than this (lean.h). -/
def leanMaxCtorScalarsSize : Nat := 1023

/-- Per-field properties: limits, size, permutation, widths, slots, alignment, bounds. -/
def RecordPlan.Shape (p : RecordPlan n) : Prop :=
  (p.objects ≤ min 255 n ∧ p.scalarBytes ≤ leanMaxCtorScalarsSize) ∧
  p.scalarBytes = (List.ofFn fun i => (p.fields i).bytes).sum ∧
  (∀ i, p.order (p.inverse i) = i ∧ p.inverse (p.order i) = i) ∧
  (∀ i : Fin n,
    let r := p.fields (p.order i)
    p.accessors i = r ∧ (p.access i).InBounds p.objects p.scalarBytes ∧
    if i.val < p.objects then r = .obj ∧ p.offsets i = i.val
    else r ≠ .obj ∧ p.offsets i % r.bytes = 0)

/-- Scalar slot `i` precedes `j`: wider first, then source order. -/
def RecordPlan.Ranked (p : RecordPlan n) (i j : Fin n) : Prop :=
  (p.fields (p.order j)).bytes < (p.fields (p.order i)).bytes ∨
  ((p.fields (p.order i)).bytes = (p.fields (p.order j)).bytes ∧
    (p.order i).val < (p.order j).val)

def RecordPlan.Valid (p : RecordPlan n) : Prop :=
  p.Shape ∧
  (∀ i j : Fin n, i ≠ j → (p.access i).Disjoint (p.access j)) ∧
  (∀ i j : Fin n, i.val < j.val →
    if j.val < p.objects then (p.order i).val < (p.order j).val
    else if i.val < p.objects then True
    else p.Ranked i j)

/-- Ordering and packing of consecutive slots `i` and `j = i + 1`. -/
def RecordPlan.Adjacent (p : RecordPlan n) (i j : Fin n) : Prop :=
  (j.val < p.objects → (p.order i).val < (p.order j).val) ∧
  (p.objects ≤ i.val →
    p.Ranked i j ∧ p.offsets i + (p.accessors i).bytes ≤ p.offsets j)

/-- A linear-size condition implying `Valid` (`valid_of_checked`). Deciding `Valid`
    directly compares every pair of fields, which is impractical for large records. -/
def RecordPlan.Checked (p : RecordPlan n) : Prop :=
  p.Shape ∧
  ∀ i : Fin (n - 1),
    p.Adjacent ⟨i.val, by have := i.isLt; omega⟩ ⟨i.val + 1, by have := i.isLt; omega⟩

instance (p : RecordPlan n) : Decidable p.Checked := by
  unfold RecordPlan.Checked RecordPlan.Shape RecordPlan.Adjacent RecordPlan.Ranked
  exact inferInstance

theorem Access.Disjoint.symm {a b : Access} (separate : a.Disjoint b) : b.Disjoint a := by
  cases a <;> cases b <;> simp only [Access.Disjoint] at * <;> omega

/-- A relation holding between consecutive indices of `[lo, hi)` holds between all
    ordered pairs, if it is transitive. -/
private theorem chain {P : Fin n → Fin n → Prop}
    (trans : ∀ {a b c : Fin n}, P a b → P b c → P a c) {lo hi : Nat} (bound : hi ≤ n)
    (step : ∀ k (lt : k + 1 < hi), lo ≤ k → P ⟨k, by omega⟩ ⟨k + 1, by omega⟩) :
    ∀ i j : Fin n, lo ≤ i.val → i.val < j.val → j.val < hi → P i j := by
  intro ⟨i, hi'⟩ ⟨j, hj⟩ low lt high
  simp only at low lt high
  induction j with
  | zero => omega
  | succ j ih =>
    by_cases eq : i = j
    · subst eq; exact step i high low
    · exact trans (ih (by omega) (by omega) (by omega)) (step j high (by omega))

private theorem RecordPlan.access_form (p : RecordPlan n) (shape : p.Shape) (k : Fin n) :
    if k.val < p.objects then p.access k = .object k.val
    else p.access k = .scalar (p.offsets k) (p.accessors k).bytes := by
  obtain ⟨accessor, -, slot⟩ := shape.2.2.2 k
  unfold access
  split at slot <;> rename_i lt <;> simp only [lt, ↓reduceIte] <;> rw [accessor]
  · simp [slot.1, slot.2]
  · simp [slot.1]

theorem RecordPlan.valid_of_checked (p : RecordPlan n) (checked : p.Checked) : p.Valid := by
  obtain ⟨shape, adjacent⟩ := checked
  have objects : p.objects ≤ n := Nat.le_trans shape.1.1 (Nat.min_le_right _ _)
  have adj : ∀ k (lt : k + 1 < n), p.Adjacent ⟨k, by omega⟩ ⟨k + 1, lt⟩ :=
    fun k _ => adjacent ⟨k, by omega⟩
  have sorted := chain (P := fun a b => (p.order a).val < (p.order b).val) (lo := 0)
    Nat.lt_trans objects (fun k lt _ => (adj k (by omega)).1 lt)
  have ranked := chain (P := p.Ranked)
    (fun {_ _ _} ab bc => by unfold Ranked at *; omega) (Nat.le_refl n)
    (fun k lt low => ((adj k lt).2 low).1)
  have packed := chain
    (P := fun a b => p.offsets a + (p.accessors a).bytes ≤ p.offsets b)
    (fun ab bc => by omega) (Nat.le_refl n) (fun k lt low => ((adj k lt).2 low).2)
  refine ⟨shape, ?_, ?_⟩
  · have ordered : ∀ i j : Fin n, i.val < j.val → (p.access i).Disjoint (p.access j) := by
      intro i j lt
      have fi := p.access_form shape i
      have fj := p.access_form shape j
      split at fi <;> split at fj <;> rw [fi, fj] <;> simp only [Access.Disjoint] <;>
        first | omega | exact .inl (packed i j (by omega) lt j.isLt)
    intro i j different
    rcases Nat.lt_or_gt_of_ne (Fin.val_ne_of_ne different) with lt | lt
    · exact ordered i j lt
    · exact (ordered j i lt).symm
  · intro i j lt
    split
    · exact sorted i j (Nat.zero_le _) lt (by assumption)
    · split
      · trivial
      · exact ranked i j (by omega) lt j.isLt

def RecordPlan.lower (p : RecordPlan n) (value : Fin n → α) : Fin n → α :=
  fun slot => value (p.order slot)

def RecordPlan.lift (p : RecordPlan n) (value : Fin n → α) : Fin n → α :=
  fun field => value (p.inverse field)

theorem RecordPlan.lift_lower (p : RecordPlan n) (valid : p.Valid) (value : Fin n → α) :
    p.lift (p.lower value) = value := by
  funext i
  simp only [lift, lower, (valid.1.2.2.1 i).1]

theorem RecordPlan.lower_lift (p : RecordPlan n) (valid : p.Valid) (value : Fin n → α) :
    p.lower (p.lift value) = value := by
  funext i
  simp only [lift, lower, (valid.1.2.2.1 i).2]

abbrev RecordPlan.Values (p : RecordPlan n) (α : Type) :=
  (i : Fin n) → (p.access i).Value α

def RecordPlan.writes (p : RecordPlan n) (values : p.Values α) : List (Write α) :=
  List.ofFn fun i => ⟨p.access i, values i⟩

theorem RecordPlan.writes_separate (p : RecordPlan n) (valid : p.Valid) (values : p.Values α) :
    (p.writes values).Pairwise (fun a b => a.access.Disjoint b.access) := by
  apply List.pairwise_iff_getElem.mpr
  intro i j hi hj lt
  simp only [writes, List.length_ofFn] at hi hj
  simpa only [writes, List.getElem_ofFn] using
    valid.2.1 ⟨i, hi⟩ ⟨j, hj⟩ (by intro eq; have h : i = j := congrArg Fin.val eq; omega)

def RecordPlan.store (p : RecordPlan n) (memory : Memory α) (values : p.Values α) : Memory α :=
  execute memory (p.writes values)

def RecordPlan.load (p : RecordPlan n) (memory : Memory α) : p.Values α :=
  fun i => (p.access i).read memory

theorem RecordPlan.load_store (p : RecordPlan n) (valid : p.Valid)
    (memory : Memory α) (values : p.Values α) :
    p.load (p.store memory values) = values := by
  funext i
  exact execute_read memory (p.writes values) (p.writes_separate valid values)
    ⟨p.access i, values i⟩ (List.mem_ofFn.mpr ⟨i, rfl⟩)

theorem RecordPlan.access_bounds (p : RecordPlan n) (valid : p.Valid) (i : Fin n) :
    (p.access i).InBounds p.objects p.scalarBytes :=
  (valid.1.2.2.2 i).2.1

/-- The byte range `(start, width)` of a field in a constructor payload, which holds
    `objects` pointers of `word` bytes followed by the scalar area. This is the
    range addressed by the emitted `sizeof(void*)*objects + offset`. -/
def RecordPlan.physical (p : RecordPlan n) (word : Nat) (i : Fin n) : Nat × Nat :=
  match p.access i with
  | .object slot => (word * slot, word)
  | .scalar offset width => (word * p.objects + offset, width)

private theorem slot_end {word slot objects : Nat} (lt : slot < objects) :
    word * slot + word ≤ word * objects := by
  have := Nat.mul_le_mul_left word (show slot + 1 ≤ objects by omega)
  rw [Nat.mul_succ] at this
  exact this

/-- Every field lies within the payload allocated by `lean_alloc_ctor(tag, objects, scalarBytes)`. -/
theorem RecordPlan.physical_bounds (p : RecordPlan n) (valid : p.Valid) (word : Nat) (i : Fin n) :
    (p.physical word i).1 + (p.physical word i).2 ≤ word * p.objects + p.scalarBytes := by
  have bounds := p.access_bounds valid i
  unfold physical
  split <;> rename_i h <;> rw [h] at bounds <;> simp only [Access.InBounds] at bounds
  · have := slot_end (word := word) bounds; omega
  · omega

/-- The physical ranges of distinct fields do not overlap, so the separate object and
    byte regions of `Memory` are a sound abstraction of the flat payload. -/
theorem RecordPlan.physical_disjoint (p : RecordPlan n) (valid : p.Valid) (word : Nat)
    (i j : Fin n) (different : i ≠ j) :
    (p.physical word i).1 + (p.physical word i).2 ≤ (p.physical word j).1 ∨
    (p.physical word j).1 + (p.physical word j).2 ≤ (p.physical word i).1 := by
  have separate := valid.2.1 i j different
  have bi := p.access_bounds valid i
  have bj := p.access_bounds valid j
  unfold physical
  split <;> rename_i hi <;> split <;> rename_i hj <;>
    rw [hi, hj] at separate <;> rw [hi] at bi <;> rw [hj] at bj <;>
    simp only [Access.Disjoint, Access.InBounds] at separate bi bj
  · rcases Nat.lt_or_gt_of_ne separate with lt | lt
    · exact .inl (slot_end lt)
    · exact .inr (slot_end lt)
  · have := slot_end (word := word) bi; omega
  · have := slot_end (word := word) bj; omega
  · omega

abbrev RecordPlan.SourceValues (p : RecordPlan n) (α : Type) :=
  (i : Fin n) → (p.access (p.inverse i)).Value α

def RecordPlan.lowerValues (p : RecordPlan n) (valid : p.Valid)
    (values : p.SourceValues α) : p.Values α :=
  fun i => cast (congrArg (fun j => (p.access j).Value α) (valid.1.2.2.1 i).2)
    (values (p.order i))

def RecordPlan.liftValues (p : RecordPlan n) (values : p.Values α) : p.SourceValues α :=
  fun i => values (p.inverse i)

theorem RecordPlan.lift_lowerValues (p : RecordPlan n) (valid : p.Valid)
    (values : p.SourceValues α) :
    p.liftValues (p.lowerValues valid values) = values := by
  funext i
  have transport (j : Fin n) (eq : j = i) :
      cast (congrArg (fun k => (p.access (p.inverse k)).Value α) eq) (values j) = values i := by
    cases eq
    rfl
  exact transport _ (valid.1.2.2.1 i).1

/-- A value conversion contract. Heap allocation and ownership are not modeled. -/
structure Codec (α β : Type) where
  lower : α → β
  lift : β → α
  roundtrip : ∀ value, lift (lower value) = value

def Codec.identity : Codec α α := ⟨id, id, fun _ => rfl⟩

def Codec.scalar (word : WordSize) (r : Repr) : Codec (Scalar r) (Boxed r) :=
  ⟨box word r, unbox r, unbox_box word r⟩

def Codec.compose (a : Codec α β) (b : Codec β γ) : Codec α γ where
  lower value := b.lower (a.lower value)
  lift value := a.lift (b.lift value)
  roundtrip value := by rw [b.roundtrip, a.roundtrip]

def Codec.pair (a : Codec α β) (b : Codec γ δ) : Codec (α × γ) (β × δ) where
  lower value := (a.lower value.1, b.lower value.2)
  lift value := (a.lift value.1, b.lift value.2)
  roundtrip value := by simp [a.roundtrip, b.roundtrip]

def Codec.list (element : Codec α β) : Codec (List α) (List β) where
  lower values := values.map element.lower
  lift values := values.map element.lift
  roundtrip values := by simp [List.map_map, Function.comp_def, element.roundtrip]

def Codec.option (element : Codec α β) : Codec (Option α) (Option β) where
  lower := Option.map element.lower
  lift := Option.map element.lift
  roundtrip value := by cases value <;> simp [element.roundtrip]

def Codec.sum (a : Codec α β) (b : Codec γ δ) : Codec (Sum α γ) (Sum β δ) where
  lower := Sum.map a.lower b.lower
  lift := Sum.map a.lift b.lift
  roundtrip value := by cases value <;> simp [a.roundtrip, b.roundtrip]

def Codec.vector (element : Codec α β) (n : Nat) : Codec (Vector α n) (Vector β n) where
  lower values := values.map element.lower
  lift values := values.map element.lift
  roundtrip values := by simp [Vector.map_map, Function.comp_def, element.roundtrip]

theorem Codec.lower_lift_image (codec : Codec α β) (value : β)
    (valid : ∃ source, codec.lower source = value) :
    codec.lower (codec.lift value) = value := by
  obtain ⟨source, rfl⟩ := valid
  rw [codec.roundtrip]

theorem Codec.list_length (element : Codec α β) (values : List α) :
    (element.list.lower values).length = values.length := by
  simp [list]

theorem Codec.list_index (element : Codec α β) (values : List α) (i : Fin values.length) :
    (element.list.lower values)[i.val]'(by simp [list]) = element.lower values[i] := by
  simp [list]

inductive SequenceKind where
  | bytes | list | fixed (length : Nat) | map
  deriving DecidableEq

inductive Storage where
  | bytes | objects
  deriving DecidableEq

structure SequencePlan where
  kind : SequenceKind
  element : Repr
  storage : Storage

def SequencePlan.Valid (p : SequencePlan) : Prop :=
  p.storage = (if p.kind = .bytes then .bytes else .objects) ∧
  (p.kind = .map → p.element = .obj) ∧
  (p.kind = .bytes → p.element = .u8)

instance (p : SequencePlan) : Decidable p.Valid := inferInstanceAs (Decidable (_ ∧ _ ∧ _))

def SequencePlan.access (p : SequencePlan) (i : Nat) : Access :=
  match p.storage with
  | .bytes => .scalar i 1
  | .objects => .object i

def SequencePlan.length (p : SequencePlan) (dynamic : Nat) : Nat :=
  match p.kind with
  | .fixed n => n
  | _ => dynamic

theorem SequencePlan.access_bounds (p : SequencePlan) (size : Nat) (i : Fin (p.length size)) :
    (p.access i).InBounds (p.length size) (p.length size) := by
  have bound := i.isLt
  cases h : p.storage <;> simp [access, h, Access.InBounds] <;> omega

theorem SequencePlan.access_separate (p : SequencePlan) (i j : Nat) (different : i ≠ j) :
    (p.access i).Disjoint (p.access j) := by
  cases h : p.storage <;> simp [access, h, Access.Disjoint] <;> omega

def SequencePlan.writes (p : SequencePlan) (size : Nat)
    (values : (i : Fin (p.length size)) → (p.access i).Value α) : List (Write α) :=
  List.ofFn fun i => ⟨p.access i, values i⟩

def SequencePlan.store (p : SequencePlan) (size : Nat) (memory : Memory α)
    (values : (i : Fin (p.length size)) → (p.access i).Value α) : Memory α :=
  execute memory (p.writes size values)

def SequencePlan.load (p : SequencePlan) (size : Nat) (memory : Memory α)
    (i : Fin (p.length size)) : (p.access i).Value α :=
  (p.access i).read memory

theorem SequencePlan.load_store (p : SequencePlan) (size : Nat) (memory : Memory α)
    (values : (i : Fin (p.length size)) → (p.access i).Value α) :
    p.load size (p.store size memory values) = values := by
  have separate : (p.writes size values).Pairwise (fun a b => a.access.Disjoint b.access) := by
    apply List.pairwise_iff_getElem.mpr
    intro i j hi hj lt
    simpa only [writes, List.getElem_ofFn] using p.access_separate i j (by omega)
  funext i
  exact execute_read memory _ separate ⟨p.access i, values i⟩ (List.mem_ofFn.mpr ⟨i, rfl⟩)

def Codec.record (plan : RecordPlan n) (valid : plan.Valid) (memory : Memory α) :
    Codec (plan.SourceValues α) (Memory α) where
  lower values := plan.store memory (plan.lowerValues valid values)
  lift memory := plan.liftValues (plan.load memory)
  roundtrip values := by rw [plan.load_store valid, plan.lift_lowerValues valid]

def Codec.sequence (plan : SequencePlan) (size : Nat) (memory : Memory α) :
    Codec ((i : Fin (plan.length size)) → (plan.access i).Value α) (Memory α) :=
  ⟨plan.store size memory, plan.load size, plan.load_store size memory⟩

/-- Maps at this seam are ordered key/value entries, not a lookup structure. -/
def Codec.entries (key : Codec α β) (value : Codec γ δ) :
    Codec (List (α × γ)) (List (β × δ)) :=
  (key.pair value).list

theorem Codec.lower_injective (codec : Codec α β) (a b : α)
    (same : codec.lower a = codec.lower b) : a = b := by
  rw [← codec.roundtrip a, same, codec.roundtrip]

theorem Codec.entries_keys (key : Codec α β) (value : Codec γ δ) (entries : List (α × γ)) :
    ((key.entries value).lower entries).map Prod.fst = (entries.map Prod.fst).map key.lower := by
  simp [Codec.entries, Codec.pair, Codec.list, Function.comp_def]

/-- Lowering keeps the keys of a map distinct. -/
theorem Codec.entries_nodup_keys (key : Codec α β) (value : Codec γ δ) (entries : List (α × γ))
    (distinct : (entries.map Prod.fst).Nodup) :
    (((key.entries value).lower entries).map Prod.fst).Nodup := by
  rw [Codec.entries_keys]
  exact List.pairwise_map.mpr (distinct.imp fun ne same => ne (key.lower_injective _ _ same))

/-! Primitive values. -/

inductive Primitive where
  | bool | u8 | s8 | u16 | s16 | u32 | s32 | u64 | s64 | f32 | f64 | char
  deriving DecidableEq

/-- Width of the C type, with `bool` and `char` as the `uint8_t` and `uint32_t` Lean uses. -/
def Primitive.bits : Primitive → Nat
  | .bool | .u8 | .s8 => 8
  | .u16 | .s16 => 16
  | .u32 | .s32 | .f32 | .char => 32
  | .u64 | .s64 | .f64 => 64

def Primitive.float : Primitive → Bool
  | .f32 | .f64 => true
  | _ => false

def Repr.float : Repr → Bool
  | .f32 | .f64 => true
  | _ => false

/-- The Lean representation chosen for a primitive is an unboxed scalar of its width and class. -/
def Primitive.Matches (p : Primitive) (r : Repr) : Prop :=
  r ≠ .obj ∧ 8 * r.bytes = p.bits ∧ p.float = r.float

instance (p : Primitive) (r : Repr) : Decidable (p.Matches r) :=
  inferInstanceAs (Decidable (_ ∧ _ ∧ _))

/-- A C signed integer of `w` bits. -/
abbrev Signed (w : Nat) := { x : Int // -2 ^ (w - 1) ≤ x ∧ x < 2 ^ (w - 1) }

private theorem two_pow_pred (w : Nat) (positive : 0 < w) :
    ((2 ^ w : Nat) : Int) = 2 * 2 ^ (w - 1) := by
  obtain ⟨k, rfl⟩ : ∃ k, w = k + 1 := ⟨w - 1, by omega⟩
  simp [Nat.pow_succ, Int.mul_comm]

/-- The signed→unsigned casts of the emitted C keep the two's complement bit pattern,
    which Lean's `IntN` stores, and the reverse cast recovers the value. -/
def Codec.signed (w : Nat) (positive : 0 < w) : Codec (Signed w) (BitVec w) where
  lower x := BitVec.ofInt w x.1
  lift b := ⟨b.toInt, by
    have lo := BitVec.le_two_mul_toInt (x := b)
    have hi := BitVec.two_mul_toInt_lt (x := b)
    have := two_pow_pred w positive
    push_cast at lo hi this
    omega⟩
  roundtrip x := by
    obtain ⟨x, lo, hi⟩ := x
    apply Subtype.ext
    simp only [BitVec.toInt_ofInt]
    have := two_pow_pred w positive
    apply Int.bmod_eq_of_le_mul_two <;> omega

theorem Codec.signed_bits (w : Nat) (positive : 0 < w) (b : BitVec w) :
    (Codec.signed w positive).lower ((Codec.signed w positive).lift b) = b :=
  BitVec.ofInt_toInt

/-- A C `bool` crosses as `(uint8_t) b` and returns as `b != 0`. -/
def Codec.bool : Codec Bool UInt8 where
  lower b := if b then 1 else 0
  lift x := x != 0
  roundtrip := by decide

/-- Lean's `Bool` is `0` or `1`, which the conversion reproduces exactly. -/
theorem Codec.bool_canonical (x : UInt8) (canonical : x = 0 ∨ x = 1) :
    Codec.bool.lower (Codec.bool.lift x) = x := by
  rcases canonical with rfl | rfl <;> rfl

/-- A component-model `char` is a Unicode scalar value. -/
def WitChar (n : UInt32) : Prop :=
  n.toNat < 0x110000 ∧ ¬(0xD800 ≤ n.toNat ∧ n.toNat ≤ 0xDFFF)

theorem witChar_iff (n : UInt32) : WitChar n ↔ n.isValidChar := by
  simp only [WitChar, UInt32.isValidChar, Nat.isValidChar]
  omega

/-- Passing the `uint32_t` of a `char` as a Lean `Char` never builds an invalid `Char`. -/
def Codec.char : Codec { n : UInt32 // WitChar n } Char where
  lower n := ⟨n.1, (witChar_iff n.1).1 n.2⟩
  lift c := ⟨c.val, (witChar_iff c.val).2 c.valid⟩
  roundtrip _ := rfl

/-! Flags. -/

/-- `n` flags, flag `i` in bit `i`. -/
def Flags.pack : (n : Nat) → (Fin n → Bool) → BitVec n
  | 0, _ => 0#0
  | n + 1, set => BitVec.cons (set (Fin.last n)) (pack n fun i => set i.castSucc)

theorem Flags.getLsbD_pack (n : Nat) (set : Fin n → Bool) (i : Fin n) :
    (pack n set).getLsbD i = set i := by
  induction n with
  | zero => exact i.elim0
  | succ n ih =>
    simp only [pack, BitVec.getLsbD_cons]
    split
    · congr; exact Fin.ext (by simp only [Fin.val_last]; omega)
    · exact ih _ ⟨i, by omega⟩

/-- Flags are `count` bits in a C integer `c`, cast to the Lean integer `lean`. -/
structure FlagsPlan where
  count : Nat
  lean : Repr
  c : Repr

def FlagsPlan.Valid (p : FlagsPlan) : Prop :=
  p.lean ≠ .obj ∧ p.c ≠ .obj ∧ p.lean.float = false ∧ p.c.float = false ∧
  p.count ≤ 8 * p.lean.bytes ∧ p.count ≤ 8 * p.c.bytes

instance (p : FlagsPlan) : Decidable p.Valid := inferInstanceAs (Decidable (_ ∧ _ ∧ _ ∧ _ ∧ _ ∧ _))

def FlagsPlan.lower (p : FlagsPlan) (set : Fin p.count → Bool) : BitVec (8 * p.lean.bytes) :=
  ((Flags.pack p.count set).setWidth (8 * p.c.bytes)).setWidth (8 * p.lean.bytes)

def FlagsPlan.lift (p : FlagsPlan) (bits : BitVec (8 * p.lean.bytes)) : Fin p.count → Bool :=
  fun i => (bits.setWidth (8 * p.c.bytes)).getLsbD i

theorem FlagsPlan.lift_lower (p : FlagsPlan) (valid : p.Valid) (set : Fin p.count → Bool) :
    p.lift (p.lower set) = set := by
  funext i
  have := i.isLt
  have := valid.2.2.2.2
  simp only [lift, lower, BitVec.getLsbD_setWidth, Flags.getLsbD_pack]
  simp [show i.val < 8 * p.lean.bytes by omega, show i.val < 8 * p.c.bytes by omega]

/-! Constructor tags. -/

/-- Lean's representation of an inductive type whose constructors have no fields. -/
def Repr.enumeration (cases : Nat) : Repr :=
  if cases ≤ 1 then .obj
  else if cases < 2 ^ 8 then .u8
  else if cases < 2 ^ 16 then .u16
  else .u32

/-- A WIT enum or variant whose case `i` is Lean constructor `i` and C discriminant `i`.
    `payloads` lists the cases with fields, which are allocated with their index as tag. -/
structure TagPlan where
  cases : Nat
  payloads : List Nat
  lean : Repr
  c : Repr

def TagPlan.Valid (p : TagPlan) : Prop :=
  p.c ≠ .obj ∧ p.c.float = false ∧ p.c.bytes ≤ 4 ∧ p.cases ≤ 2 ^ (8 * p.c.bytes) ∧
  (∀ i ∈ p.payloads, i < p.cases ∧ i ≤ leanMaxCtorTag) ∧
  p.lean = (if p.payloads = [] then Repr.enumeration p.cases else .obj)

instance (p : TagPlan) : Decidable p.Valid := inferInstanceAs (Decidable (_ ∧ _ ∧ _ ∧ _ ∧ _ ∧ _))

/-- Every tag is preserved by the integer casts between the C discriminant and an
    unboxed Lean enumeration. -/
theorem TagPlan.tag_fits (p : TagPlan) (valid : p.Valid) (tag : Nat) (lt : tag < p.cases) :
    tag < 2 ^ (8 * p.c.bytes) ∧ (p.lean ≠ .obj → tag < 2 ^ (8 * p.lean.bytes)) := by
  refine ⟨by have := valid.2.2.2.1; omega, fun unboxed => ?_⟩
  have lean := valid.2.2.2.2.2
  by_cases empty : p.payloads = []
  · simp only [empty, ite_true, Repr.enumeration] at lean
    by_cases one : p.cases ≤ 1
    · simp [one] at lean; exact absurd lean unboxed
    by_cases byte : p.cases < 2 ^ 8
    · simp [one, byte] at lean; rw [lean]; simp [Repr.bytes]; omega
    by_cases short : p.cases < 2 ^ 16
    · simp [one, byte, short] at lean; rw [lean]; simp [Repr.bytes]; omega
    · simp [one, byte, short] at lean; rw [lean]; simp [Repr.bytes]
      have := valid.2.2.2.1
      have := Nat.pow_le_pow_right (by decide : 0 < 2) (Nat.mul_le_mul_left 8 valid.2.2.1)
      omega
  · simp [empty] at lean; exact absurd lean unboxed

end WitBridgeABI
