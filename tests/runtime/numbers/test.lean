import Test
import Std.Data.HashMap

-- Keeps the scalar in a `Std.HashMap` so the test needs the `Std` library.
initialize scalarRef : IO.Ref (Std.HashMap Nat UInt32) ← IO.mkRef {}

@[export lean_exports_test_numbers_numbers_roundtrip_u8] def rtU8 : Test.Numbers.Export.roundtripU8 := pure
@[export lean_exports_test_numbers_numbers_roundtrip_s8] def rtS8 : Test.Numbers.Export.roundtripS8 := pure
@[export lean_exports_test_numbers_numbers_roundtrip_u16] def rtU16 : Test.Numbers.Export.roundtripU16 := pure
@[export lean_exports_test_numbers_numbers_roundtrip_s16] def rtS16 : Test.Numbers.Export.roundtripS16 := pure
@[export lean_exports_test_numbers_numbers_roundtrip_u32] def rtU32 : Test.Numbers.Export.roundtripU32 := pure
@[export lean_exports_test_numbers_numbers_roundtrip_s32] def rtS32 : Test.Numbers.Export.roundtripS32 := pure
@[export lean_exports_test_numbers_numbers_roundtrip_u64] def rtU64 : Test.Numbers.Export.roundtripU64 := pure
@[export lean_exports_test_numbers_numbers_roundtrip_s64] def rtS64 : Test.Numbers.Export.roundtripS64 := pure
@[export lean_exports_test_numbers_numbers_roundtrip_f32] def rtF32 : Test.Numbers.Export.roundtripF32 := pure
@[export lean_exports_test_numbers_numbers_roundtrip_f64] def rtF64 : Test.Numbers.Export.roundtripF64 := pure
@[export lean_exports_test_numbers_numbers_roundtrip_char] def rtChar : Test.Numbers.Export.roundtripChar := pure

@[export lean_exports_test_numbers_numbers_set_scalar] def setScalar : Test.Numbers.Export.setScalar :=
  fun a => scalarRef.modify (·.insert 0 a)

@[export lean_exports_test_numbers_numbers_get_scalar] def getScalar : Test.Numbers.Export.getScalar :=
  return (← scalarRef.get).getD 0 0
