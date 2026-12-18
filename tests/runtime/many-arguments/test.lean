import Test

-- Terminates the component if an argument was transported incorrectly.
def check (ok : Bool) : BaseIO Unit :=
  if ok then pure () else discard (IO.Process.exit 1 : IO Unit).toBaseIO

@[export lean_exports_test_many_arguments_to_test_many_arguments]
def manyArguments : Test.ToTest.Export.manyArguments :=
  fun a1 a2 a3 a4 a5 a6 a7 a8 a9 a10 a11 a12 a13 a14 a15 a16 => do
    check (a1 == 1 && a2 == 2 && a3 == 3 && a4 == 4 && a5 == 5 && a6 == 6 && a7 == 7 && a8 == 8)
    check (a9 == 9 && a10 == 10 && a11 == 11 && a12 == 12 && a13 == 13 && a14 == 14 && a15 == 15 && a16 == 16)
