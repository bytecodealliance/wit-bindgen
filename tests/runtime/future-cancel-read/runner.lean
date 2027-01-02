--@ args = '--rename my:test/i=test --async-imports'
--@ wasmtime-flags = '-Wcomponent-model-async'
import Runner
open Runner

def check (name : String) (ok : Bool) : IO Unit :=
  unless ok do throw (IO.userError s!"check failed: {name}")

def body : IO Unit := do
  do
    let (reader, writer) ← (Future.new : BaseIO (FutureReader UInt32 × FutureWriter UInt32))
    let sub ← I.cancelBeforeRead reader
    check "returned 1" ((← sub.state) == .returned)
    let (st, buf) ← writer.write 0
    check "dropped 1" (st.state == .dropped && st.count == 0)
    buf.release
    writer.drop

  do
    let (reader, writer) ← (Future.new : BaseIO (FutureReader UInt32 × FutureWriter UInt32))
    let sub ← I.cancelAfterRead reader
    check "returned 2" ((← sub.state) == .returned)
    let (st, buf) ← writer.write 0
    check "dropped 2" (st.state == .dropped && st.count == 0)
    buf.release
    writer.drop

  do
    let (dataReader, dataWriter) ← (Future.new : BaseIO (FutureReader UInt32 × FutureWriter UInt32))
    let (signalReader, signalWriter) ← (Future.new : BaseIO (FutureReader Unit × FutureWriter Unit))
    let task ← I.startReadThenCancel dataReader signalReader
    check "started" ((← task.state) == .started)

    let (st, buf) ← dataWriter.write 4
    check "data written" (st.state == .completed && st.count == 0)
    buf.release
    let (st, buf) ← signalWriter.write ()
    check "signal written" (st.state == .completed && st.count == 0)
    buf.release

    let set ← WaitableSet.new
    set.join (← task.handle)
    let ev ← set.wait
    check "subtask event" (ev.event == WaitEvent.subtask && ev.waitable == (← task.handle))
    check "returned 3" (ev.code == 2)
    WaitableSet.leave (← task.handle)
    task.drop
    set.drop

@[export lean_exports_runner_run] def run : Runner.Export.run := do
  let r ← (do
    try body
    catch e =>
      IO.eprintln s!"{e}"
      IO.Process.exit 1 : IO Unit).toBaseIO
  discard <| pure r

