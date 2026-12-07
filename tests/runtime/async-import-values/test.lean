--@ args = '--rename my:test/i=test'
import Test
open Test

@[export lean_exports_test_many] def many : I.Export.many := fun x y z =>
  pure (x.toUInt64 + y.length.toUInt64 + z.a.length.toUInt64 + z.b.toUInt64)

@[export lean_exports_test_one] def one : I.Export.one := fun z =>
  pure { a := z.a ++ "!", b := z.b + 1 }

@[export lean_exports_test_text] def text : I.Export.text := fun x => pure (x ++ x)

@[export lean_exports_test_nothing] def nothing : I.Export.nothing := pure ()

@[export lean_exports_test_scalar] def scalar : I.Export.scalar := fun x => pure (x * 2)
