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
  let (reader, writer) ← (Future.new : BaseIO (FutureReader String × FutureWriter String))
  let ping ← I.ping reader "world"
  check "ping started" ((← ping.state) == .started)
  let (st, buf) ← writer.write "hello"
  check "write completed" (!st.isBlocked && st.state == .completed)
  writer.drop
  buf.release
  let result ← finish ping
  let (st, buf) ← result.read
  check "read completed" (!st.isBlocked && st.state == .completed)
  let got ← buf.take 1
  buf.release
  result.drop
  check "ping result" (got[0]! == "helloworld")

  let (reader, writer) ← (Future.new : BaseIO (FutureReader String × FutureWriter String))
  let pong ← I.pong reader
  check "pong started" ((← pong.state) == .started)
  let (st, buf) ← writer.write got[0]!
  check "write 2 completed" (!st.isBlocked && st.state == .completed)
  writer.drop
  buf.release
  check "pong result" ((← finish pong) == "helloworld")

@[export lean_exports_runner_run] def run : Runner.Export.run := do
  let r ← (do
    try body
    catch e =>
      IO.eprintln s!"{e}"
      IO.Process.exit 1 : IO Unit).toBaseIO
  discard <| pure r
