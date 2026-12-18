--@ args = '--rename my:test/i=test --async-imports'
--@ wasmtime-flags = '-Wcomponent-model-async'
import Runner
open Runner

def check (name : String) (ok : Bool) : IO Unit :=
  unless ok do throw (IO.userError s!"check failed: {name}")

def body : IO Unit := do
  let (reader, writer) ← (Future.new : BaseIO (FutureReader Unit × FutureWriter Unit))
  let sub ← I.pendingImport reader
  check "started" ((← sub.state) == .started)
  check "handle" ((← sub.handle) != 0)

  let (st, buf) ← writer.write ()
  check "written" (st.state == .completed && st.count == 0)
  buf.release
  writer.drop

  let set ← WaitableSet.new
  set.join (← sub.handle)
  let ev ← set.wait
  check "subtask event" (ev.event == WaitEvent.subtask && ev.waitable == (← sub.handle))
  check "returned" (ev.code == 2)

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

