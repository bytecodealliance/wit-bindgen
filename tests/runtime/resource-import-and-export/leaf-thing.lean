--@ args = '--rename test:resource-import-and-export/test=test'
import LeafThing
open LeafThing.Test

structure MyThing where
  value : IO.Ref UInt32

instance : TypeName MyThing := unsafe TypeName.mk _ `MyThing

def orDie (act : IO α) [Inhabited α] : BaseIO α := do
  match ← act.toBaseIO with
  | .ok v => pure v
  | .error e =>
    let _ ← (IO.eprintln s!"{e}").toBaseIO
    let _ ← (IO.Process.exit 1 : IO Unit).toBaseIO
    pure default

def valueRef (d : Dynamic) : IO (IO.Ref UInt32) := do
  match d.get? MyThing with
  | some t => pure t.value
  | none => throw (IO.userError "not a MyThing")

@[export lean_exports_test_constructor_thing] def newThing : Export.Thing.new := fun v => do
  pure (Dynamic.mk (MyThing.mk (← IO.mkRef (v + 1))))
@[export lean_exports_test_method_thing_foo] def foo : Export.Thing.foo := fun self =>
  orDie do pure ((← (← valueRef self).get) + 2)
@[export lean_exports_test_method_thing_bar] def bar : Export.Thing.bar := fun self v =>
  orDie do (← valueRef self).set (v + 3)
@[export lean_exports_test_static_thing_baz] def baz : Export.Thing.baz := fun a b => do
  let total ← orDie do
    pure ((← (← valueRef a).get) + 2 + (← (← valueRef b).get) + 2 + 4)
  newThing total
