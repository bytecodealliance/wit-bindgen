--@ args = '--rename a:b/i=test'
--@ wasmtime-flags = '-Wcomponent-model-async'
import Runner

def check (name : String) (ok : Bool) : IO Unit :=
  unless ok do throw (IO.userError s!"check failed: {name}")

def body : IO Unit := do
  Runner.I.oneArgument 1
  check "one-result" ((← Runner.I.oneResult) == 2)
  check "one-argument-and-result" ((← Runner.I.oneArgumentAndResult 3) == 4)
  Runner.I.twoArguments 5 6
  check "two-arguments-and-result" ((← Runner.I.twoArgumentsAndResult 7 8) == 9)

@[export lean_exports_runner_run] def run : Runner.Export.run := do
  let r ← (do
    try body
    catch e =>
      IO.eprintln s!"{e}"
      IO.Process.exit 1 : IO Unit).toBaseIO
  discard <| pure r
