--@ args = '--rename my:test/i=test --async-imports'
--@ wasmtime-flags = '-Wcomponent-model-async'
import Runner
open Runner

def check (name : String) (ok : Bool) : IO Unit :=
  unless ok do throw (IO.userError s!"check failed: {name}")

def body : IO Unit := do
  -- Call an import and cancel it.
  do
    let (reader, writer) ← (Future.new : BaseIO (FutureReader Unit × FutureWriter Unit))
    let sub ← I.pendingImport reader
    check "started" ((← sub.state) == .started)
    check "handle" ((← sub.handle) != 0)
    check "cancelled" ((← sub.cancel) == .returnedCancelled)
    sub.drop

    let (st, buf) ← writer.write ()
    check "dropped" (st.state == .dropped && st.count == 0)
    buf.release
    writer.drop

  -- One import in "started", one in "starting", then cancel both.
  do
    let (reader1, writer1) ← (Future.new : BaseIO (FutureReader Unit × FutureWriter Unit))
    let (reader2, writer2) ← (Future.new : BaseIO (FutureReader Unit × FutureWriter Unit))

    let sub1 ← I.pendingImport reader1
    check "started" ((← sub1.state) == .started)

    -- With backpressure set the second task cannot start.
    I.backpressureSet true
    let sub2 ← I.pendingImport reader2
    check "starting" ((← sub2.state) == .starting)

    check "cancel 1" ((← sub1.cancel) == .returnedCancelled)
    sub1.drop
    check "cancel 2" ((← sub2.cancel) == .startedCancelled)
    sub2.drop

    -- The second task never started, so its readable end is still ours.
    reader2.drop

    let (st, buf) ← writer1.write ()
    check "dropped 1" (st.state == .dropped && st.count == 0)
    buf.release
    writer1.drop
    let (st, buf) ← writer2.write ()
    check "dropped 2" (st.state == .dropped && st.count == 0)
    buf.release
    writer2.drop

    I.backpressureSet false

@[export lean_exports_runner_run] def run : Runner.Export.run := do
  let r ← (do
    try body
    catch e =>
      IO.eprintln s!"{e}"
      IO.Process.exit 1 : IO Unit).toBaseIO
  discard <| pure r

