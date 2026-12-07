--@ args = '--rename test:flavorful/to-test=test'
import Test
open Test.ToTest

-- Terminates the component if the argument was transported incorrectly.
def check (ok : Bool) : BaseIO Unit :=
  if ok then pure () else discard (IO.Process.exit 1 : IO Unit).toBaseIO

initialize resultReturned : IO.Ref Bool ← IO.mkRef false

@[export lean_exports_test_f_list_in_record1] def fListInRecord1 : Export.fListInRecord1 :=
  fun a => check (a.a == "list_in_record1")
@[export lean_exports_test_f_list_in_record2] def fListInRecord2 : Export.fListInRecord2 :=
  pure ⟨"list_in_record2"⟩
@[export lean_exports_test_f_list_in_record3] def fListInRecord3 : Export.fListInRecord3 :=
  fun a => do check (a.a == "list_in_record3 input"); pure ⟨"list_in_record3 output"⟩
@[export lean_exports_test_f_list_in_record4] def fListInRecord4 : Export.fListInRecord4 :=
  fun a => do check (a.a == "input4"); pure ⟨"result4"⟩
@[export lean_exports_test_f_list_in_variant1] def fListInVariant1 : Export.fListInVariant1 :=
  fun a b => do
    check (a == some "foo")
    check (match b with | .error e => e == "bar" | .ok _ => false)
@[export lean_exports_test_f_list_in_variant2] def fListInVariant2 : Export.fListInVariant2 := pure (some "list_in_variant2")
@[export lean_exports_test_f_list_in_variant3] def fListInVariant3 : Export.fListInVariant3 :=
  fun a => do check (a == some "input3"); pure (some "output3")
@[export lean_exports_test_errno_result] def errnoResult : Export.errnoResult := do
  if ← resultReturned.get then pure (.ok ())
  else
    resultReturned.set true
    pure (.error .b)
@[export lean_exports_test_list_typedefs] def listTypedefs : Export.listTypedefs :=
  fun a c => do
    check (a == "typedef1" && c == #["typedef2"])
    pure ("typedef3".toUTF8, #["typedef4"])
@[export lean_exports_test_list_of_variants] def listOfVariants : Export.listOfVariants :=
  fun a b c => do
    check (a == #[true, false] && c == #[.success, .a])
    check (b.size == 2 && (match b[0]!, b[1]! with | .ok _, .error _ => true | _, _ => false))
    pure (#[false, true], #[.error (), .ok ()], #[.a, .b])
