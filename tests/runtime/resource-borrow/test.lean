--@ args = '--rename test:resource-borrow/to-test=test'
import Test

structure Thing where
  state : UInt32

instance : TypeName Thing := unsafe TypeName.mk _ `Thing

@[export lean_exports_test_constructor_thing] def newThing : Test.ToTest.Export.Thing.new :=
  fun v => pure (Dynamic.mk (Thing.mk (v + 1)))

@[export lean_exports_test_foo] def foo : Test.ToTest.Export.foo :=
  fun v => pure (match v.get? Thing with
    | some t => t.state + 2
    | none => 0)
