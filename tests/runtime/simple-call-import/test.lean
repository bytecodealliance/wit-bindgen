--@ args = '--rename a:b/i=test'
import Test

@[export lean_exports_test_f] def f : Test.I.Export.f := pure ()
