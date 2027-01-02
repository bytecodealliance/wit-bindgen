import Test
open Test.ToTest

@[export lean_exports_test_records_to_test_multiple_results] def multipleResults : Export.multipleResults :=
  pure (4, 5)

@[export lean_exports_test_records_to_test_swap_tuple] def swapTuple : Export.swapTuple :=
  fun (a, b) => pure (b, a)

@[export lean_exports_test_records_to_test_roundtrip_flags1] def rtFlags1 : Export.roundtripFlags1 := pure
@[export lean_exports_test_records_to_test_roundtrip_flags2] def rtFlags2 : Export.roundtripFlags2 := pure

@[export lean_exports_test_records_to_test_roundtrip_flags3] def rtFlags3 : Export.roundtripFlags3 :=
  fun a b c => pure (a, b, c)

@[export lean_exports_test_records_to_test_roundtrip_record1] def rtRecord1 : Export.roundtripRecord1 := pure

@[export lean_exports_test_records_to_test_tuple1] def tuple1 : Export.tuple1 := pure
