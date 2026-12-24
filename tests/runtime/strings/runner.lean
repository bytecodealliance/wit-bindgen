import Runner
open Runner.ToTest

def check (name : String) (ok : Bool) : IO Unit :=
  unless ok do throw (IO.userError s!"check failed: {name}")

def body : IO Unit := do
  takeBasic "latin utf16"
  check "unicode" ((← returnUnicode) == "🚀🚀🚀 𠈄𓀀")
  check "empty" ((← returnEmpty) == "")
  check "roundtrip" ((← roundtrip "🚀🚀🚀 𠈄𓀀") == "🚀🚀🚀 𠈄𓀀")
  check "nul" ((← roundtrip "a\x00b") == "a\x00b")

@[export lean_exports_runner_run] def run : Runner.Export.run := do
  let r ← (do
    try body
    catch e =>
      IO.eprintln s!"{e}"
      IO.Process.exit 1 : IO Unit).toBaseIO
  discard <| pure r
