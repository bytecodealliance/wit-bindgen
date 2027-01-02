import Test
open Test.ToTest

@[export lean_exports_test_threads_to_test_sum] def sum : Export.sum := fun n =>
  pure ((List.range n.toNat).foldl (fun a i => a + i.toUInt64) 0)
