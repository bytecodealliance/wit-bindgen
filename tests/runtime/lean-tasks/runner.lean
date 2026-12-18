import Runner
open Runner.ToTest

def body : IO Unit := do
  let tasks := (List.range 4).map fun i => Task.spawn fun _ => (List.range (1000 * (i + 1))).foldl (· + ·) 0
  unless tasks.map Task.get == [499500, 1999000, 4498500, 7998000] do
    throw (IO.userError "Task.spawn")
  unless (← sum 100) == 4950 do throw (IO.userError "sum")

@[export lean_exports_runner_run] def run : Runner.Export.run := do
  let r ← (do
    try body
    catch e =>
      IO.eprintln s!"{e}"
      IO.Process.exit 1 : IO Unit).toBaseIO
  discard <| pure r
