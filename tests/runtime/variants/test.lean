import Test
open Test.ToTest

@[export lean_exports_test_variants_to_test_roundtrip_option] def rtOption : Export.roundtripOption :=
  fun a => pure (a.map fun f => f.toUInt8)

@[export lean_exports_test_variants_to_test_roundtrip_result] def rtResult : Export.roundtripResult :=
  fun a => pure (match a with
    | .ok v => .ok v.toFloat
    | .error e => .error e.toUInt8)

@[export lean_exports_test_variants_to_test_roundtrip_enum] def rtEnum : Export.roundtripEnum := pure
@[export lean_exports_test_variants_to_test_invert_bool] def invertBool : Export.invertBool := fun a => pure (!a)
@[export lean_exports_test_variants_to_test_variant_casts] def variantCasts : Export.variantCasts := pure
@[export lean_exports_test_variants_to_test_variant_zeros] def variantZeros : Export.variantZeros := pure
@[export lean_exports_test_variants_to_test_variant_typedefs] def variantTypedefs : Export.variantTypedefs :=
  fun _ _ _ => pure ()
@[export lean_exports_test_variants_to_test_variant_enums] def variantEnums : Export.variantEnums :=
  fun a b c => pure (a, b, c)
