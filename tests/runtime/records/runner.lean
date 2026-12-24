import Runner
open Runner.ToTest

def check (name : String) (ok : Bool) : IO Unit :=
  unless ok do throw (IO.userError s!"check failed: {name}")

def body : IO Unit := do
  let (a, b) ← multipleResults
  check "multiple" (a == 4 && b == 5)
  check "swap" ((← swapTuple (1, 2)) == (2, 1))
  check "flags1" ((← roundtripFlags1 F1.a) == F1.a)
  check "flags1-empty" ((← roundtripFlags1 ⟨0⟩) == ⟨0⟩)
  check "flags1-both" ((← roundtripFlags1 ⟨F1.a.bits ||| F1.b.bits⟩) == ⟨3⟩)
  check "flags2" ((← roundtripFlags2 ⟨F2.c.bits ||| F2.e.bits⟩) == ⟨5⟩)
  let r ← roundtripFlags3 Flag8.b0 Flag16.b1 Flag32.b2
  check "flags3" (r == (Flag8.b0, Flag16.b1, Flag32.b2))
  check "record" ((← roundtripRecord1 ⟨8, ⟨0⟩⟩) == ⟨8, ⟨0⟩⟩)
  check "record-flags" ((← roundtripRecord1 ⟨0, ⟨3⟩⟩) == ⟨0, ⟨3⟩⟩)
  check "tuple1" ((← tuple1 1) == 1)

@[export lean_exports_runner_run] def run : Runner.Export.run := do
  let r ← (do
    try body
    catch e =>
      IO.eprintln s!"{e}"
      IO.Process.exit 1 : IO Unit).toBaseIO
  discard <| pure r

