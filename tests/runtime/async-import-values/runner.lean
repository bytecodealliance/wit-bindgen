--@ args = '--rename my:test/i=test --async-imports'
--@ wasmtime-flags = '-Wcomponent-model-async'
import Runner
open Runner

def check (name : String) (ok : Bool) : IO Unit :=
  unless ok do throw (IO.userError s!"check failed: {name}")

/-- Waits for the subtask to return, then takes its result. -/
def finish (sub : Subtask α) : IO α := do
  if (← sub.state) != .returned then
    let set ← WaitableSet.new
    set.join (← sub.handle)
    let ev ← set.wait
    check "event" (ev.event == WaitEvent.subtask)
    sub.update ev.code
    WaitableSet.leave (← sub.handle)
    set.drop
  check "returned" ((← sub.state) == .returned)
  let r ← sub.result
  sub.drop
  match r with
  | some v => pure v
  | none => throw (IO.userError "no result")

def body : IO Unit := do
  check "many" ((← finish (← I.many 1 "abc" ⟨"de", 10⟩)) == 1 + 3 + 2 + 10)
  let r ← finish (← I.one ⟨"hi", 41⟩)
  check "one" (r.a == "hi!" && r.b == 42)
  check "text" ((← finish (← I.text "ab")) == "abab")
  finish (← I.nothing)
  check "scalar" ((← finish (← I.scalar 21)) == 42)
  -- A result is only available once.
  let sub ← I.scalar 1
  let _ ← finish sub
  check "no second result" ((← sub.result).isNone)

@[export lean_exports_runner_run] def run : Runner.Export.run := do
  let r ← (do
    try body
    catch e =>
      IO.eprintln s!"{e}"
      IO.Process.exit 1 : IO Unit).toBaseIO
  discard <| pure r
