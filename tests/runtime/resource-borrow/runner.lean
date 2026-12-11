import Runner
open Runner.ToTest

def check (name : String) (ok : Bool) : IO Unit :=
  unless ok do throw (IO.userError s!"check failed: {name}")

def body : IO Unit := do
  let thing ← Thing.new 42
  check "foo" ((← foo thing) == 42 + 1 + 2)
  thing.drop

@[export lean_exports_runner_run] def run : Runner.Export.run := do
  let r ← (do
    try body
    catch e =>
      IO.eprintln s!"{e}"
      IO.Process.exit 1 : IO Unit).toBaseIO
  discard <| pure r

