--@ args = '--rename my:test/i=test --async-imports'
--@ wasmtime-flags = '-Wcomponent-model-async'
import Runner
open Runner

def check (name : String) (ok : Bool) : IO Unit :=
  unless ok do throw (IO.userError s!"check failed: {name}")

def body : IO Unit := do
  let set ← WaitableSet.new
  let str := "hello"

  do
    let (reader, writer) ← (Future.new : BaseIO (FutureReader String × FutureWriter String))
    let (st, buf) ← writer.write str
    check "blocked 1" st.isBlocked
    I.takeThenDrop reader
    set.join writer.handle
    let ev ← set.wait
    check "write event" (ev.event == WaitEvent.futureWrite && ev.waitable == writer.handle)
    check "dropped 1" (ev.status.state == .dropped)
    buf.release
    WaitableSet.leave writer.handle
    writer.drop

  do
    let (reader, writer) ← (Future.new : BaseIO (FutureReader String × FutureWriter String))
    let (st, buf) ← writer.write str
    check "blocked 2" st.isBlocked
    let st ← writer.cancel
    check "cancelled" (st.state == .cancelled && st.count == 0)
    buf.release
    reader.drop
    let (st, buf) ← writer.write str
    check "dropped 2" (st.state == .dropped && st.count == 0)
    buf.release
    writer.drop

  do
    let (reader, writer) ← (Future.new : BaseIO (FutureReader String × FutureWriter String))
    let (st, buf) ← writer.write str
    check "blocked 3" st.isBlocked
    let sub ← I.readAndDrop reader
    check "returned" ((← sub.state) == .returned)
    let st ← writer.cancel
    check "completed" (st.state == .completed && st.count == 0)
    buf.release
    writer.drop

  set.drop

@[export lean_exports_runner_run] def run : Runner.Export.run := do
  let r ← (do
    try body
    catch e =>
      IO.eprintln s!"{e}"
      IO.Process.exit 1 : IO Unit).toBaseIO
  discard <| pure r

