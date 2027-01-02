--@ args = '--rename my:test/i=test --async-exports'
import Test
open Test

def check (name : String) (ok : Bool) : BaseIO Unit :=
  unless ok do
    let _ ← (do IO.eprintln s!"check failed: {name}"; IO.Process.exit 1 : IO Unit).toBaseIO

@[export lean_exports_test_ping] def ping : I.Export.ping := fun x y ret => do
  let set ← WaitableSet.new
  let (st, buf) ← x.read
  check "ping blocked" st.isBlocked
  set.join x.handle
  pure <| .waitOn set fun ev => do
    check "ping read" (ev.event == WaitEvent.futureRead && ev.waitable == x.handle)
    check "ping completed" (ev.status.state == .completed)
    let got ← buf.take 1
    buf.release
    WaitableSet.leave x.handle
    x.drop
    let (reader, writer) ← (Future.new : BaseIO (FutureReader String × FutureWriter String))
    ret reader
    let (st, wbuf) ← writer.write (got[0]! ++ y)
    check "ping write blocked" st.isBlocked
    set.join writer.handle
    pure <| .waitOn set fun ev => do
      check "ping written" (ev.event == WaitEvent.futureWrite && ev.waitable == writer.handle)
      check "ping write completed" (ev.status.state == .completed)
      wbuf.release
      WaitableSet.leave writer.handle
      writer.drop
      set.drop
      pure .exit

@[export lean_exports_test_pong] def pong : I.Export.pong := fun x ret => do
  let set ← WaitableSet.new
  let (st, buf) ← x.read
  check "pong blocked" st.isBlocked
  set.join x.handle
  pure <| .waitOn set fun ev => do
    check "pong read" (ev.event == WaitEvent.futureRead && ev.waitable == x.handle)
    check "pong completed" (ev.status.state == .completed)
    let got ← buf.take 1
    buf.release
    WaitableSet.leave x.handle
    x.drop
    set.drop
    ret got[0]!
    pure .exit
