--@ args = '--generate-threading-helpers'
--@ wasmtime-flags = '-Wcomponent-model-async,component-model-threading -Sp3'
import Runner
open Runner
open Runner.ToTest

def body : IO Unit := do
  let me ← Thread.index
  let done ← IO.mkRef (0 : Nat)
  let child ← IO.mkRef (0 : UInt32)
  Thread.spawn do
    child.set (← Thread.index)
    done.set (← sum 100).toNat
  -- Threads only switch at yields, so wait for the new one by yielding.
  let mut n := 0
  while (← done.get) == 0 && n < 1000 do
    Thread.yield
    n := n + 1
  unless (← done.get) == 4950 do throw (IO.userError "thread did not finish")
  unless (← child.get) != me do throw (IO.userError "thread index")

@[export lean_exports_runner_run] def run : Runner.Export.run := do
  let r ← (do
    try body
    catch e =>
      IO.eprintln s!"{e}"
      IO.Process.exit 1 : IO Unit).toBaseIO
  discard <| pure r
