import Test
open Test.ToTest

@[export lean_exports_test_strings_to_test_take_basic] def takeBasic : Export.takeBasic :=
  fun s => do
    if s != "latin utf16" then discard (IO.Process.exit 1 : IO Unit).toBaseIO

@[export lean_exports_test_strings_to_test_return_unicode] def returnUnicode : Export.returnUnicode :=
  pure "🚀🚀🚀 𠈄𓀀"

@[export lean_exports_test_strings_to_test_return_empty] def returnEmpty : Export.returnEmpty := pure ""

@[export lean_exports_test_strings_to_test_roundtrip] def roundtrip : Export.roundtrip := pure
