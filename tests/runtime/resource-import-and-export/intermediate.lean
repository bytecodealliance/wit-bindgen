--@ args = '--rename test:resource-import-and-export/test=test'
import Intermediate
open Intermediate.Test

/-- An exported thing wrapping an imported one. -/
structure MyThing where
  thing : Thing

instance : TypeName MyThing := unsafe TypeName.mk _ `MyThing

def orDie (act : IO α) [Inhabited α] : BaseIO α := do
  match ← act.toBaseIO with
  | .ok v => pure v
  | .error e =>
    let _ ← (IO.eprintln s!"{e}").toBaseIO
    let _ ← (IO.Process.exit 1 : IO Unit).toBaseIO
    pure default

def inner (d : Dynamic) : IO Thing := do
  match d.get? MyThing with
  | some t => pure t.thing
  | none => throw (IO.userError "not a MyThing")

@[export lean_exports_intermediate_toplevel_export] def toplevelExport :
    Intermediate.Export.toplevelExport := fun a => Intermediate.toplevelImport a

@[export lean_exports_test_constructor_thing] def newThing : Export.Thing.new := fun v => do
  pure (Dynamic.mk (MyThing.mk (← Thing.new (v + 1))))

@[export lean_exports_test_method_thing_foo] def foo : Export.Thing.foo := fun self =>
  orDie do pure ((← (← inner self).foo) + 2)

@[export lean_exports_test_method_thing_bar] def bar : Export.Thing.bar := fun self v =>
  orDie do (← inner self).bar (v + 3)

@[export lean_exports_test_static_thing_baz] def baz : Export.Thing.baz := fun a b => do
  let ret ← orDie do
    let tmp ← Thing.baz (← inner a) (← inner b)
    let ret := (← tmp.foo) + 4
    tmp.drop
    pure ret
  newThing ret
