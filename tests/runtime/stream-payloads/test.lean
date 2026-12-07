--@ args = '--rename my:test/i=test'
import Test
open Test

-- The runner exercises the streams and futures itself; these only need to exist.
@[export lean_exports_test_take_unit] def takeUnit : Test.I.Export.takeUnit := fun x => x.drop
@[export lean_exports_test_take_u8] def takeU8 : Test.I.Export.takeU8 := fun x => x.drop
@[export lean_exports_test_take_s16] def takeS16 : Test.I.Export.takeS16 := fun x => x.drop
@[export lean_exports_test_take_u32] def takeU32 : Test.I.Export.takeU32 := fun x => x.drop
@[export lean_exports_test_take_s64] def takeS64 : Test.I.Export.takeS64 := fun x => x.drop
@[export lean_exports_test_take_f32] def takeF32 : Test.I.Export.takeF32 := fun x => x.drop
@[export lean_exports_test_take_f64] def takeF64 : Test.I.Export.takeF64 := fun x => x.drop
def need (name : String) (ok : Bool) : BaseIO Unit :=
  if ok then pure () else do
    let _ ← (IO.eprintln s!"check failed: {name}").toBaseIO
    let _ ← (IO.Process.exit 1 : IO Unit).toBaseIO

-- Bools and chars cannot be passed within a component, only between components.
@[export lean_exports_test_take_bool] def takeBool : Test.I.Export.takeBool := fun x => do
  let (st, buf) ← x.read 3
  need "bool: read completes" (!st.isBlocked && st.state == .completed && st.count == 3)
  need "bool: items" ((← buf.take st.count) == #[true, false, true])
  buf.release
  x.drop
@[export lean_exports_test_future_unit] def futureUnit : Test.I.Export.futureUnit := fun x => x.drop
@[export lean_exports_test_future_u8] def futureU8 : Test.I.Export.futureU8 := fun x => x.drop
@[export lean_exports_test_future_f64] def futureF64 : Test.I.Export.futureF64 := fun x => x.drop
@[export lean_exports_test_future_char] def futureChar : Test.I.Export.futureChar := fun x => do
  let (st, buf) ← x.read
  need "char: read completes" (!st.isBlocked && st.state == .completed && st.count == 0)
  need "char: value" ((← buf.take 1) == #['λ'])
  buf.release
  x.drop

@[export lean_exports_test_take_string] def takeString : Test.I.Export.takeString := fun x => do
  let (st, buf) ← x.read 3
  need "string: read completes" (!st.isBlocked && st.state == .completed && st.count == 3)
  need "string: items" ((← buf.take st.count) == #["a", "", "héllo λ"])
  -- The items were consumed.
  need "string: taken once" ((← buf.take st.count).isEmpty)
  buf.release
  x.drop
@[export lean_exports_test_take_entry] def takeEntry : Test.I.Export.takeEntry := fun x => do
  let (st, buf) ← x.read 2
  need "entry: read completes" (!st.isBlocked && st.state == .completed && st.count == 2)
  need "entry: items" ((← buf.take st.count) == #[{ name := "one", values := #[1, 2] }, { name := "", values := #[] }])
  buf.release
  x.drop
@[export lean_exports_test_future_option] def futureOption : Test.I.Export.futureOption := fun x => do
  let (st, buf) ← x.read
  need "option: read completes" (!st.isBlocked && st.state == .completed)
  need "option: value" ((← buf.take 1) == #[some "present"])
  buf.release
  x.drop
