import Runner
open Runner.Exports

def check (name : String) (ok : Bool) : IO Unit :=
  unless ok do throw (IO.userError s!"check failed: {name}")

def body : IO Unit := do
  match ← testImports with
  | .ok () => pure ()
  | .error e => throw (IO.userError e)

  let x ← X.new 5
  check "x" ((← x.getA) == 5)
  x.setA 10
  check "x set" ((← x.getA) == 10)
  let z1 ← Z.new 10
  check "z1" ((← z1.getA) == 10)
  let z2 ← Z.new 20
  check "z2" ((← z2.getA) == 20)

  let xadd ← X.add x 5
  check "x add" ((← xadd.getA) == 15)

  let zadd ← add z1 z2
  check "z add" ((← zadd.getA) == 30)

  let start ← Z.numDropped
  z1.drop
  z2.drop
  consume xadd
  let stop ← Z.numDropped
  if start != 0 then
    check "dropped" (stop == start + 2)

  let k ← KebabCase.new 7
  check "kebab" ((← k.getA) == 7)
  check "kebab owned" ((← KebabCase.takeOwned k) == 7)

@[export lean_exports_runner_run] def run : Runner.Export.run := do
  let r ← (do
    try body
    catch e =>
      IO.eprintln s!"{e}"
      IO.Process.exit 1 : IO Unit).toBaseIO
  discard <| pure r
