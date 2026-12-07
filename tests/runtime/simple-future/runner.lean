--@ args = '--rename my:test/i=test'
--@ wasmtime-flags = '-Wcomponent-model-async'
import Runner
open Runner

def check (name : String) (ok : Bool) : IO Unit :=
  unless ok do throw (IO.userError s!"check failed: {name}")

/-- Writes a future that the import then handles with `f`, and checks how the write ends. -/
def scenario (f : FutureReader Unit → BaseIO Unit) (expected : WaitableState) : IO Unit := do
  let (reader, writer) ← (Future.new : BaseIO (FutureReader Unit × FutureWriter Unit))
  let (status, buf) ← writer.write ()
  check "write blocks" status.isBlocked
  f reader
  let set ← WaitableSet.new
  set.join writer.handle
  let ev ← set.wait
  check "event" (ev.event == WaitEvent.futureWrite)
  check "waitable" (ev.waitable == writer.handle)
  check "state" (ev.status.state == expected)
  check "count" (ev.status.count == 0)
  writer.drop
  set.drop
  buf.release

def body : IO Unit := do
  scenario I.readFuture .completed
  scenario I.dropFuture .dropped

@[export lean_exports_runner_run] def run : Runner.Export.run := do
  let r ← (do
    try body
    catch e =>
      IO.eprintln s!"{e}"
      IO.Process.exit 1 : IO Unit).toBaseIO
  discard <| pure r
