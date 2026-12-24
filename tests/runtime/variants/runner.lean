import Runner
open Runner.ToTest

def check (name : String) (ok : Bool) : IO Unit :=
  unless ok do throw (IO.userError s!"check failed: {name}")

def body : IO Unit := do
  check "option1" ((← roundtripOption (some 1)) == some 1)
  check "option-none" ((← roundtripOption none) == none)
  check "option2" ((← roundtripOption (some 2)) == some 2)
  match ← roundtripResult (.ok 2) with
  | .ok v => check "result-ok" (v == 2.0)
  | .error _ => check "result-ok" false
  match ← roundtripResult (.error 5.3) with
  | .error e => check "result-err" (e == 5)
  | .ok _ => check "result-err" false
  check "enum-a" ((← roundtripEnum .a) == .a)
  check "enum-b" ((← roundtripEnum .b) == .b)
  check "invert-true" ((← invertBool true) == false)
  check "invert-false" ((← invertBool false) == true)
  let c1 : Casts := (.a 1, .a 2, .a 3, .a 4, .a 5, .a 6)
  check "casts-a" ((← variantCasts c1) == c1)
  let c2 : Casts := (.b 1, .b 2, .b 3, .b 4, .b 5, .b 6)
  check "casts-b" ((← variantCasts c2) == c2)
  let z1 : Zeros := (.a 1, .a 2, .a 3, .a 4)
  check "zeros-a" ((← variantZeros z1) == z1)
  let z2 : Zeros := (.b, .b, .b, .b)
  check "zeros-b" ((← variantZeros z2) == z2)
  variantTypedefs none false (.error ())
  let (a, b, c) ← variantEnums true (.ok ()) .success
  check "enums" (a == true && c == .success && (match b with | .ok _ => true | .error _ => false))
  let (_, b, c) ← variantEnums false (.error ()) .b
  check "enums-err" (c == .b && (match b with | .error _ => true | .ok _ => false))

@[export lean_exports_runner_run] def run : Runner.Export.run := do
  let r ← (do
    try body
    catch e =>
      IO.eprintln s!"{e}"
      IO.Process.exit 1 : IO Unit).toBaseIO
  discard <| pure r
