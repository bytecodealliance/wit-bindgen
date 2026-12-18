import Test
open Test.I

@[export lean_exports_my_test_i_make] def make : Export.make :=
  fun message => Test.ErrorContext.new message

-- `e` is a new handle owned by this export, so it is dropped here.
@[export lean_exports_my_test_i_message] def message : Export.message :=
  fun e => do
    let m ← e.value.debugMessage
    e.value.drop
    pure m
