import Resources
open Resources

structure X where
  a : IO.Ref Int32

structure Z where
  a : Int32

structure KebabCase where
  a : UInt32

instance : TypeName X := unsafe TypeName.mk _ `X
instance : TypeName Z := unsafe TypeName.mk _ `Z
instance : TypeName KebabCase := unsafe TypeName.mk _ `KebabCase

def check (name : String) (ok : Bool) : IO Unit :=
  unless ok do throw (IO.userError s!"check failed: {name}")

def xRef (d : Dynamic) : IO (IO.Ref Int32) := do
  match d.get? X with
  | some x => pure x.a
  | none => throw (IO.userError "not an X")

def zValue (d : Dynamic) : IO Int32 := do
  match d.get? Z with
  | some z => pure z.a
  | none => throw (IO.userError "not a Z")

def kebabValue (d : Dynamic) : IO UInt32 := do
  match d.get? KebabCase with
  | some k => pure k.a
  | none => throw (IO.userError "not a KebabCase")

/-- Runs `act`, which cannot fail, as a `BaseIO` that exits the process on error. -/
def orDie (act : IO α) [Inhabited α] : BaseIO α := do
  match ← act.toBaseIO with
  | .ok v => pure v
  | .error e =>
    let _ ← (IO.eprintln s!"{e}").toBaseIO
    let _ ← (IO.Process.exit 1 : IO Unit).toBaseIO
    pure default

@[export lean_exports_constructor_x] def newX : Exports.Export.X.new := fun a => do
  pure (Dynamic.mk (X.mk (← IO.mkRef a)))
@[export lean_exports_method_x_get_a] def getX : Exports.Export.X.getA := fun self =>
  orDie do (← xRef self).get
@[export lean_exports_method_x_set_a] def setX : Exports.Export.X.setA := fun self a =>
  orDie do (← xRef self).set a
@[export lean_exports_static_x_add] def addX : Exports.Export.X.add := fun x a => do
  orDie do (← xRef x).modify (· + a)
  pure x

@[export lean_exports_constructor_z] def newZ : Exports.Export.Z.new := fun a =>
  pure (Dynamic.mk (Z.mk a))
@[export lean_exports_method_z_get_a] def getZ : Exports.Export.Z.getA := fun self =>
  orDie (zValue self)
-- Lean cannot observe drops of a representation, and zero tells the runner so.
@[export lean_exports_static_z_num_dropped] def numDropped : Exports.Export.Z.numDropped :=
  pure 0
@[export lean_exports_add] def addZ : Exports.Export.add := fun a b => do
  let c ← orDie (do pure ((← zValue a) + (← zValue b)))
  pure (Dynamic.mk (Z.mk c))
@[export lean_exports_consume] def consume : Exports.Export.consume := fun _ => pure ()

@[export lean_exports_constructor_kebab_case] def newKebab : Exports.Export.KebabCase.new :=
  fun a => pure (Dynamic.mk (KebabCase.mk a))
@[export lean_exports_method_kebab_case_get_a] def getKebab : Exports.Export.KebabCase.getA :=
  fun self => orDie (kebabValue self)
@[export lean_exports_static_kebab_case_take_owned] def takeOwned :
    Exports.Export.KebabCase.takeOwned := fun k => orDie (kebabValue k)

def testImportsBody : IO Unit := do
  let y ← Imports.Y.new 10
  check "get" ((← y.getA) == 10)
  y.setA 20
  check "set" ((← y.getA) == 20)
  let y2 ← Imports.Y.add y 10
  check "add" ((← y2.getA) == 30)
  y.drop
  let y1 ← Imports.Y.new 1
  let y2m ← Imports.Y.new 2
  check "multiple" ((← y1.getA) == 1 && (← y2m.getA) == 2)
  y1.setA 10
  y2m.setA 20
  check "multiple set" ((← y1.getA) == 10 && (← y2m.getA) == 20)
  let y3 ← Imports.Y.add y1 20
  let y4 ← Imports.Y.add y2m 30
  check "multiple add" ((← y3.getA) == 30 && (← y4.getA) == 50)
  y1.drop
  y2m.drop

@[export lean_exports_test_imports] def testImports : Exports.Export.testImports := do
  match ← testImportsBody.toBaseIO with
  | .ok () => pure (.ok ())
  | .error e => pure (.error s!"{e}")
