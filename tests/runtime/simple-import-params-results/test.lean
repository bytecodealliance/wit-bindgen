--@ args = '--rename a:b/i=test'
import Test

def need (name : String) (ok : Bool) : BaseIO Unit :=
  if ok then pure () else do
    let _ ← (IO.eprintln s!"check failed: {name}").toBaseIO
    let _ ← (IO.Process.exit 1 : IO Unit).toBaseIO

@[export lean_exports_test_one_argument] def oneArgument : Test.I.Export.oneArgument :=
  fun x => need "x" (x == 1)
@[export lean_exports_test_one_result] def oneResult : Test.I.Export.oneResult := pure 2
@[export lean_exports_test_one_argument_and_result] def oneArgumentAndResult : Test.I.Export.oneArgumentAndResult :=
  fun x => do need "x" (x == 3); pure 4
@[export lean_exports_test_two_arguments] def twoArguments : Test.I.Export.twoArguments :=
  fun x y => do need "x" (x == 5); need "y" (y == 6)
@[export lean_exports_test_two_arguments_and_result] def twoArgumentsAndResult : Test.I.Export.twoArgumentsAndResult :=
  fun x y => do need "x" (x == 7); need "y" (y == 8); pure 9
