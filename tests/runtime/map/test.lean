--@ wasmtime-flags = '-Wcomponent-model-map'
import Test
open Test.ToTest

def swap {α β : Type} (a : Array (α × β)) : Array (β × α) := a.map fun (k, v) => (v, k)

@[export lean_exports_test_maps_to_test_named_roundtrip] def namedRt : Export.namedRoundtrip := fun a => pure (swap a)
@[export lean_exports_test_maps_to_test_bytes_roundtrip] def bytesRt : Export.bytesRoundtrip := pure
@[export lean_exports_test_maps_to_test_empty_roundtrip] def emptyRt : Export.emptyRoundtrip := pure
@[export lean_exports_test_maps_to_test_option_roundtrip] def optionRt : Export.optionRoundtrip := pure
@[export lean_exports_test_maps_to_test_record_roundtrip] def recordRt : Export.recordRoundtrip := pure
@[export lean_exports_test_maps_to_test_inline_roundtrip] def inlineRt : Export.inlineRoundtrip := fun a => pure (swap a)
@[export lean_exports_test_maps_to_test_large_roundtrip] def largeRt : Export.largeRoundtrip := pure
@[export lean_exports_test_maps_to_test_multi_param_roundtrip] def multiRt : Export.multiParamRoundtrip :=
  fun a b => pure (swap a, b)
@[export lean_exports_test_maps_to_test_nested_roundtrip] def nestedRt : Export.nestedRoundtrip := pure
@[export lean_exports_test_maps_to_test_variant_roundtrip] def variantRt : Export.variantRoundtrip := pure
@[export lean_exports_test_maps_to_test_result_roundtrip] def resultRt : Export.resultRoundtrip := pure
@[export lean_exports_test_maps_to_test_tuple_roundtrip] def tupleRt : Export.tupleRoundtrip := pure
@[export lean_exports_test_maps_to_test_single_entry_roundtrip] def singleRt : Export.singleEntryRoundtrip := pure
