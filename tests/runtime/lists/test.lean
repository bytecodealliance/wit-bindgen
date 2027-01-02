import Test
open Test.ToTest

-- Terminates the component if the argument was transported incorrectly.
def check (ok : Bool) : BaseIO Unit :=
  if ok then pure () else discard (IO.Process.exit 1 : IO Unit).toBaseIO

@[export lean_exports_test_lists_to_test_allocated_bytes] def allocatedBytes : Export.allocatedBytes := pure 0
@[export lean_exports_test_lists_to_test_empty_list_param] def emptyListParam : Export.emptyListParam :=
  fun a => check (a.size == 0)
@[export lean_exports_test_lists_to_test_empty_string_param] def emptyStringParam : Export.emptyStringParam :=
  fun a => check (a == "")
@[export lean_exports_test_lists_to_test_empty_list_result] def emptyListResult : Export.emptyListResult := pure ByteArray.empty
@[export lean_exports_test_lists_to_test_empty_string_result] def emptyStringResult : Export.emptyStringResult := pure ""
@[export lean_exports_test_lists_to_test_list_param] def listParam : Export.listParam :=
  fun a => check (a.toList == [1, 2, 3, 4])
@[export lean_exports_test_lists_to_test_list_param2] def listParam2 : Export.listParam2 :=
  fun a => check (a == "foo")
@[export lean_exports_test_lists_to_test_list_param3] def listParam3 : Export.listParam3 :=
  fun a => check (a == #["foo", "bar", "baz"])
@[export lean_exports_test_lists_to_test_list_param4] def listParam4 : Export.listParam4 :=
  fun a => check (a == #[#["foo", "bar"], #["baz"]])
@[export lean_exports_test_lists_to_test_list_param5] def listParam5 : Export.listParam5 :=
  fun a => check (a == #[(1, 2, 3), (4, 5, 6)])
@[export lean_exports_test_lists_to_test_list_param_large] def listParamLarge : Export.listParamLarge :=
  fun a => check (a.size == 1000)
@[export lean_exports_test_lists_to_test_list_result] def listResult : Export.listResult :=
  pure (ByteArray.mk #[1, 2, 3, 4, 5])
@[export lean_exports_test_lists_to_test_list_result2] def listResult2 : Export.listResult2 := pure "hello!"
@[export lean_exports_test_lists_to_test_list_result3] def listResult3 : Export.listResult3 := pure #["hello,", "world!"]
@[export lean_exports_test_lists_to_test_list_minmax8] def minmax8 : Export.listMinmax8 := fun a b => pure (a, b)
@[export lean_exports_test_lists_to_test_list_minmax16] def minmax16 : Export.listMinmax16 := fun a b => pure (a, b)
@[export lean_exports_test_lists_to_test_list_minmax32] def minmax32 : Export.listMinmax32 := fun a b => pure (a, b)
@[export lean_exports_test_lists_to_test_list_minmax64] def minmax64 : Export.listMinmax64 := fun a b => pure (a, b)
@[export lean_exports_test_lists_to_test_list_minmax_float] def minmaxFloat : Export.listMinmaxFloat := fun a b => pure (a, b)
@[export lean_exports_test_lists_to_test_list_roundtrip] def listRoundtrip : Export.listRoundtrip := pure
@[export lean_exports_test_lists_to_test_string_roundtrip] def stringRoundtrip : Export.stringRoundtrip := pure
@[export lean_exports_test_lists_to_test_wasi_http_headers_roundtrip] def headersRoundtrip : Export.wasiHttpHeadersRoundtrip := pure
