--@ args = '--rename test:resource-import-and-export/test=test'
import Runner
open Runner.Test

def check (name : String) (ok : Bool) : IO Unit :=
  unless ok do throw (IO.userError s!"check failed: {name}")

def body : IO Unit := do
  let thing1 ← Thing.new 42
  -- 42 + 1 (constructor) + 1 (constructor) + 2 (foo) + 2 (foo)
  check "foo" ((← thing1.foo) == 48)
  -- 33 + 3 (bar) + 3 (bar) + 2 (foo) + 2 (foo)
  thing1.bar 33
  check "bar" ((← thing1.foo) == 43)
  let thing2 ← Thing.new 81
  let thing3 ← Thing.baz thing1 thing2
  check "baz" ((← thing3.foo) == 33 + 3 + 3 + 81 + 1 + 1 + 2 + 2 + 4 + 1 + 2 + 4 + 1 + 1 + 2 + 2)

@[export lean_exports_runner_run] def run : Runner.Export.run := do
  let r ← (do
    try body
    catch e =>
      IO.eprintln s!"{e}"
      IO.Process.exit 1 : IO Unit).toBaseIO
  discard <| pure r
