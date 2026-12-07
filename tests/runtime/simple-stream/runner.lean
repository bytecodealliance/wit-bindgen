--@ args = '--rename my:test/i=test --async-imports'
--@ wasmtime-flags = '-Wcomponent-model-async'
import Runner
open Runner

def check (name : String) (ok : Bool) : IO Unit :=
  unless ok do throw (IO.userError s!"check failed: {name}")

def body : IO Unit := do
  let (reader, writer) ← (Stream.new : BaseIO (StreamReader Unit × StreamWriter Unit))

  -- write 1 item
  let (st, buf) ← writer.write #[()]
  check "blocked" st.isBlocked

  -- start the subtask
  let sub ← I.readStream reader
  check "started" ((← sub.state) == .started)

  -- wait for the write to complete
  let set ← WaitableSet.new
  set.join writer.handle
  let ev ← set.wait
  check "event" (ev.event == WaitEvent.streamWrite && ev.waitable == writer.handle)
  check "completed" (ev.status.state == .completed && ev.status.count == 1)
  buf.release

  -- write 2 items
  let (st, buf) ← writer.write #[(), ()]
  check "write 2" (!st.isBlocked && st.state == .completed && st.count == 2)
  buf.release

  -- write, but see it dropped
  let (st, buf) ← writer.write #[(), ()]
  check "blocked again" st.isBlocked
  let ev ← set.wait
  check "dropped event" (ev.event == WaitEvent.streamWrite && ev.waitable == writer.handle)
  check "dropped" (ev.status.state == .dropped && ev.status.count == 0)
  buf.release

  WaitableSet.leave writer.handle
  writer.drop

  -- wait for the subtask to complete
  set.join (← sub.handle)
  let ev ← set.wait
  check "subtask event" (ev.event == WaitEvent.subtask && ev.waitable == (← sub.handle))
  sub.update ev.code
  check "returned" ((← sub.state) == .returned)
  WaitableSet.leave (← sub.handle)
  sub.drop
  set.drop

@[export lean_exports_runner_run] def run : Runner.Export.run := do
  let r ← (do
    try body
    catch e =>
      IO.eprintln s!"{e}"
      IO.Process.exit 1 : IO Unit).toBaseIO
  discard <| pure r
