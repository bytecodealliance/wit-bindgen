import Test
open Test.ToTest

-- Sums on a Task, which runs on a thread on wasm32-wasip3 and inline otherwise.
@[export lean_exports_test_tasks_to_test_sum] def sum : Export.sum := fun n => do
  let t ← IO.asTask (pure ((List.range n.toNat).foldl (fun a i => a + i.toUInt64) 0))
  match t.get with
  | .ok v => pure v
  | .error _ => pure 0
