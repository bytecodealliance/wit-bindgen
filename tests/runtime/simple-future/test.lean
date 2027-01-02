--@ args = '--rename my:test/i=test'
import Test
open Test

def need (name : String) (ok : Bool) : BaseIO Unit :=
  if ok then pure () else do
    let _ ← (IO.eprintln s!"check failed: {name}").toBaseIO
    let _ ← (IO.Process.exit 1 : IO Unit).toBaseIO

@[export lean_exports_test_read_future] def readFuture : Test.I.Export.readFuture :=
  fun x => do
    let (status, _) ← x.read
    need "not blocked" (!status.isBlocked)
    need "completed" (status.state == .completed)
    need "count" (status.count == 0)
    x.drop

@[export lean_exports_test_drop_future] def dropFuture : Test.I.Export.dropFuture :=
  fun x => x.drop
