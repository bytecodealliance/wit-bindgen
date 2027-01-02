--@ args = '--rename my:test/i=test --async-imports'
--@ wasmtime-flags = '-Wcomponent-model-async'
import Runner
open Runner

def check (name : String) (ok : Bool) : IO Unit :=
  unless ok do throw (IO.userError s!"check failed: {name}")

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
  let tasks := (List.range 4).map fun i =>
    Task.spawn fun _ => (List.range (1000 * (i + 1))).foldl (· + ·) 0
  check "Task.spawn" (tasks.map Task.get == [499500, 1999000, 4498500, 7998000])

  let task ← IO.asTask (pure ((List.range 100).foldl (fun a i => a + i.toUInt64) 0))
  check "IO.asTask" (match task.get with
    | .ok v => v == 4950
    | .error _ => false)

  check "echo" ((← finish (← I.echo "hi")) == "hi!")

  let p ← finish (← I.makePoint 3 4)
  check "point" (p.x == 3 && p.y == 4 && p.label == "(3, 4)")

  let reader ← finish (← I.words #["ignored"])
  let (st, buf) ← reader.read 3
  check "words read" (!st.isBlocked && st.state == .completed && st.count == 3)
  check "words" ((← buf.take st.count) == #["a", "bb", "ccc"])
  buf.release
  reader.drop

@[export lean_exports_runner_run] def run : Runner.Export.run := do
  let r ← (do
    try body
    catch e =>
      IO.eprintln s!"{e}"
      IO.Process.exit 1 : IO Unit).toBaseIO
  discard <| pure r
