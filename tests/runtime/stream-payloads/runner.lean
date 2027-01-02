--@ args = '--rename my:test/i=test'
--@ wasmtime-flags = '-Wcomponent-model-async'
import Runner
open Runner

def check (name : String) (ok : Bool) : IO Unit :=
  unless ok do throw (IO.userError s!"check failed: {name}")

/-- Writes `items` to a stream and reads them back within this component. -/
def streamLoopback [StreamOps α] [BufOps α] [BEq α] (name : String) (items : Array α) : IO Unit := do
  let (r, w) ← (Stream.new : BaseIO (StreamReader α × StreamWriter α))
  let (st, wbuf) ← w.write items
  check s!"{name}: write blocks" st.isBlocked
  let (rst, rbuf) ← r.read items.size.toUInt32
  check s!"{name}: read does not block" (!rst.isBlocked)
  check s!"{name}: read completes" (rst.state == .completed)
  check s!"{name}: read count" (rst.count == items.size.toUInt32)
  check s!"{name}: items" ((← rbuf.take rst.count) == items)
  let set ← WaitableSet.new
  set.join w.handle
  let ev ← set.wait
  check s!"{name}: event" (ev.event == WaitEvent.streamWrite && ev.waitable == w.handle)
  check s!"{name}: write completes " (ev.status.state == .completed)
  check s!"{name}: write count" (ev.status.count == items.size.toUInt32)
  WaitableSet.leave w.handle
  w.drop
  r.drop
  set.drop
  wbuf.release

/-- Writes `v` to a future and reads it back within this component. -/
def futureLoopback [FutureOps α] [BufOps α] [BEq α] (name : String) (v : α) : IO Unit := do
  let (r, w) ← (Future.new : BaseIO (FutureReader α × FutureWriter α))
  let (st, wbuf) ← w.write v
  check s!"{name}: write blocks" st.isBlocked
  let (rst, rbuf) ← r.read
  check s!"{name}: read completes" (!rst.isBlocked && rst.state == .completed)
  check s!"{name}: value" ((← rbuf.take 1) == #[v])
  let set ← WaitableSet.new
  set.join w.handle
  let ev ← set.wait
  check s!"{name}: event" (ev.event == WaitEvent.futureWrite && ev.waitable == w.handle)
  -- A future transfers its value without counting it.
  check s!"{name}: write completes" (ev.status.state == .completed && ev.status.count == 0)
  WaitableSet.leave w.handle
  w.drop
  r.drop
  set.drop
  wbuf.release

/-- A partially read stream: dropping the reader ends the write. -/
def partialRead : IO Unit := do
  let (r, w) ← (Stream.new : BaseIO (StreamReader UInt8 × StreamWriter UInt8))
  let (st, wbuf) ← w.write #[1, 2, 3]
  check "partial: write blocks" st.isBlocked
  let (rst, rbuf) ← r.read 2
  check "partial: read count" (rst.count == 2)
  check "partial: items" ((← rbuf.take rst.count) == #[1, 2])
  r.drop
  let set ← WaitableSet.new
  set.join w.handle
  let ev ← set.wait
  check "partial: write dropped" (ev.status.state == .dropped)
  check "partial: write count" (ev.status.count == 2)
  WaitableSet.leave w.handle
  w.drop
  set.drop
  wbuf.release

/-- Reading with nothing written blocks, and can be cancelled. -/
def cancelRead : IO Unit := do
  let (r, w) ← (Stream.new : BaseIO (StreamReader UInt8 × StreamWriter UInt8))
  let (st, rbuf) ← r.read 4
  check "cancel: read blocks" st.isBlocked
  let cst ← r.cancel
  check "cancel: cancelled" (cst.state == .cancelled && cst.count == 0)
  r.drop
  w.drop
  rbuf.release

/-- Passes the reader of a new stream to the import `f`, which drops it. -/
def handOffStream [StreamOps α] (f : StreamReader α → BaseIO Unit) : IO Unit := do
  let (r, w) ← (Stream.new : BaseIO (StreamReader α × StreamWriter α))
  f r
  w.drop

def handOffFuture [FutureOps α] [Inhabited α] (f : FutureReader α → BaseIO Unit) : IO Unit := do
  let (r, w) ← (Future.new : BaseIO (FutureReader α × FutureWriter α))
  let (st, buf) ← w.write default
  f r
  check "hand off: write blocks" st.isBlocked
  let set ← WaitableSet.new
  set.join w.handle
  let ev ← set.wait
  check "hand off: write dropped" (ev.status.state == .dropped)
  WaitableSet.leave w.handle
  w.drop
  set.drop
  buf.release

/-- Writes to a stream of bools, which the other component reads. -/
def crossStream : IO Unit := do
  let (r, w) ← (Stream.new : BaseIO (StreamReader Bool × StreamWriter Bool))
  let (st, buf) ← w.write #[true, false, true]
  check "cross stream: write blocks" st.isBlocked
  I.takeBool r
  let set ← WaitableSet.new
  set.join w.handle
  let ev ← set.wait
  -- The other component dropped the reader after reading everything.
  check "cross stream: write count" (ev.status.state == .dropped && ev.status.count == 3)
  WaitableSet.leave w.handle
  w.drop
  set.drop
  buf.release

/-- Writes to a future of chars, which the other component reads. -/
def crossFuture : IO Unit := do
  let (r, w) ← (Future.new : BaseIO (FutureReader Char × FutureWriter Char))
  let (st, buf) ← w.write 'λ'
  check "cross future: write blocks" st.isBlocked
  I.futureChar r
  let set ← WaitableSet.new
  set.join w.handle
  let ev ← set.wait
  check "cross future: write completes" (ev.status.state == .completed && ev.status.count == 0)
  WaitableSet.leave w.handle
  w.drop
  set.drop
  buf.release

/-- Writes `xs` to a stream that `f` reads, for payloads that only cross components. -/
def crossValues [StreamOps α] [BufOps α] (name : String) (xs : Array α)
    (f : StreamReader α → BaseIO Unit) : IO Unit := do
  let (r, w) ← (Stream.new : BaseIO (StreamReader α × StreamWriter α))
  let (st, buf) ← w.write xs
  check s!"{name}: write blocks" st.isBlocked
  f r
  let set ← WaitableSet.new
  set.join w.handle
  let ev ← set.wait
  check s!"{name}: written" (ev.status.state == .dropped && ev.status.count == xs.size.toUInt32)
  WaitableSet.leave w.handle
  w.drop
  set.drop
  buf.release

def crossOption : IO Unit := do
  let (r, w) ← (Future.new : BaseIO (FutureReader (Option String) × FutureWriter (Option String)))
  let (st, buf) ← w.write (some "present")
  check "option: write blocks" st.isBlocked
  I.futureOption r
  let set ← WaitableSet.new
  set.join w.handle
  let ev ← set.wait
  check "option: write completes" (ev.status.state == .completed)
  WaitableSet.leave w.handle
  w.drop
  set.drop
  buf.release

def body : IO Unit := do
  crossValues "string" #["a", "", "héllo λ"] I.takeString
  crossValues "entry" #[{ name := "one", values := #[1, 2] }, { name := "", values := #[] }] I.takeEntry
  crossOption
  handOffStream I.takeUnit
  handOffStream I.takeU8
  handOffStream I.takeS16
  handOffStream I.takeU32
  handOffStream I.takeS64
  handOffStream I.takeF32
  handOffStream I.takeF64
  handOffFuture I.futureUnit
  handOffFuture I.futureU8
  handOffFuture I.futureF64
  streamLoopback "unit" #[(), (), ()]
  streamLoopback "u8" (#[1, 2, 255] : Array UInt8)
  streamLoopback "s16" (#[-1, 0, 32767, -32768] : Array Int16)
  streamLoopback "u32" (#[0, 0xFFFFFFFF] : Array UInt32)
  streamLoopback "s64" (#[-9223372036854775808, 9223372036854775807] : Array Int64)
  streamLoopback "f32" (#[1.5, -2.25] : Array Float32)
  streamLoopback "f64" (#[1.5, -2.25, 1e300] : Array Float)
  crossStream
  futureLoopback "unit" ()
  futureLoopback "u8" (7 : UInt8)
  futureLoopback "f64" (2.5 : Float)
  crossFuture
  partialRead
  cancelRead

@[export lean_exports_runner_run] def run : Runner.Export.run := do
  let r ← (do
    try body
    catch e =>
      IO.eprintln s!"{e}"
      IO.Process.exit 1 : IO Unit).toBaseIO
  discard <| pure r
