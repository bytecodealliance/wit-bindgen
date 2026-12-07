import Runner
open Runner.ToTest

def check (name : String) (ok : Bool) : IO Unit :=
  unless ok do throw (IO.userError s!"check failed: {name}")

def body : IO Unit := do
  fListInRecord1 ⟨"list_in_record1"⟩
  check "record2" ((← fListInRecord2).a == "list_in_record2")
  check "record3" ((← fListInRecord3 ⟨"list_in_record3 input"⟩).a == "list_in_record3 output")
  check "record4" ((← fListInRecord4 ⟨"input4"⟩).a == "result4")
  fListInVariant1 (some "foo") (.error "bar")
  check "variant2" ((← fListInVariant2) == some "list_in_variant2")
  check "variant3" ((← fListInVariant3 (some "input3")) == some "output3")
  match ← errnoResult with
  | .error e => check "errno-b" (e == .b)
  | .ok _ => check "errno-b" false
  match ← errnoResult with
  | .ok _ => pure ()
  | .error _ => check "errno-ok" false
  let (a, c) ← listTypedefs "typedef1" #["typedef2"]
  check "typedefs" (a == "typedef3".toUTF8 && c == #["typedef4"])
  let (a, b, c) ← listOfVariants #[true, false] #[.ok (), .error ()] #[.success, .a]
  check "variants-a" (a == #[false, true] && c == #[.a, .b])
  check "variants-b" (b.size == 2 && (match b[0]!, b[1]! with | .error _, .ok _ => true | _, _ => false))

@[export lean_exports_runner_run] def run : Runner.Export.run := do
  let r ← (do
    try body
    catch e =>
      IO.eprintln s!"{e}"
      IO.Process.exit 1 : IO Unit).toBaseIO
  discard <| pure r
