--@ wasmtime-flags = '-Wcomponent-model-fixed-length-lists'
import Test
open Test.ToTest

@[export lean_exports_test_fixed_length_lists_to_test_list_param] def listParam : Export.listParam :=
  fun a => if a == #v[1, 2, 3, 4] then pure () else discard (IO.Process.exit 1 : IO Unit).toBaseIO
@[export lean_exports_test_fixed_length_lists_to_test_list_param2] def listParam2 : Export.listParam2 :=
  fun a => if a == #v[#v[1, 2], #v[3, 4]] then pure () else discard (IO.Process.exit 1 : IO Unit).toBaseIO
@[export lean_exports_test_fixed_length_lists_to_test_list_param3] def listParam3 : Export.listParam3 :=
  fun a =>
    let expected := Vector.ofFn (n := 20) fun i =>
      let v : Int32 := Int32.ofInt (i.val + 1 : Nat)
      if i.val % 2 == 0 then -v else v
    if a == expected then pure () else discard (IO.Process.exit 1 : IO Unit).toBaseIO
@[export lean_exports_test_fixed_length_lists_to_test_list_result] def listResult : Export.listResult :=
  pure #v[48, 49, 65, 66, 97, 98, 128, 255]
@[export lean_exports_test_fixed_length_lists_to_test_list_minmax16] def listMinmax16 : Export.listMinmax16 :=
  fun a b => pure (a, b)
@[export lean_exports_test_fixed_length_lists_to_test_list_minmax_float] def listMinmaxFloat : Export.listMinmaxFloat :=
  fun a b => pure (a, b)
@[export lean_exports_test_fixed_length_lists_to_test_list_roundtrip] def listRoundtrip : Export.listRoundtrip :=
  fun a => pure a
@[export lean_exports_test_fixed_length_lists_to_test_nested_roundtrip] def nestedRoundtrip : Export.nestedRoundtrip :=
  fun a b => pure (a, b)
@[export lean_exports_test_fixed_length_lists_to_test_large_roundtrip] def largeRoundtrip : Export.largeRoundtrip :=
  fun a b => pure (a, b)
@[export lean_exports_test_fixed_length_lists_to_test_nightmare_on_cpp] def nightmareOnCpp : Export.nightmareOnCpp :=
  fun a => pure a
