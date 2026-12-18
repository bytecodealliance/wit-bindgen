import Leaf
open Leaf

structure Y where
  a : IO.Ref Int32

instance : TypeName Y := unsafe TypeName.mk _ `Y

def orDie (act : IO α) [Inhabited α] : BaseIO α := do
  match ← act.toBaseIO with
  | .ok v => pure v
  | .error e =>
    let _ ← (IO.eprintln s!"{e}").toBaseIO
    let _ ← (IO.Process.exit 1 : IO Unit).toBaseIO
    pure default

def yRef (d : Dynamic) : IO (IO.Ref Int32) := do
  match d.get? Y with
  | some y => pure y.a
  | none => throw (IO.userError "not a Y")

@[export lean_imports_constructor_y] def newY : Imports.Export.Y.new := fun a => do
  pure (Dynamic.mk (Y.mk (← IO.mkRef a)))
@[export lean_imports_method_y_get_a] def getY : Imports.Export.Y.getA := fun self =>
  orDie do (← yRef self).get
@[export lean_imports_method_y_set_a] def setY : Imports.Export.Y.setA := fun self a =>
  orDie do (← yRef self).set a
@[export lean_imports_static_y_add] def addY : Imports.Export.Y.add := fun y a => do
  let v ← orDie do (← yRef y).get
  pure (Dynamic.mk (Y.mk (← IO.mkRef (v + a))))
