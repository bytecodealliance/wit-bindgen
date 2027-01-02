--@ wasmtime-flags = '-Wcomponent-model-accessors'
import Runner
open Runner.I

def check (name : String) (ok : Bool) : IO Unit :=
  unless ok do throw (IO.userError s!"check failed: {name}")

def isErr (r : Except String Unit) (msg : String) : Bool :=
  match r with | .error e => e == msg | .ok _ => false

def isOk (r : Except String Unit) : Bool :=
  match r with | .ok _ => true | .error _ => false

def body : IO Unit := do
  check "counter0" ((← getCounter) == 0)
  setCounter 5
  check "counter5" ((← getCounter) == 5)
  setCounter 0xFFFFFFFF
  check "counter-max" ((← getCounter) == 0xFFFFFFFF)
  check "read-only" ((← getReadOnly) == "read only")
  check "bounded0" ((← getBounded) == 0)
  check "set-ok" (isOk (← setBounded 10))
  check "bounded10" ((← getBounded) == 10)
  check "set-err" (isErr (← setBounded 101) "101 is out of bounds")
  check "bounded-kept" ((← getBounded) == 10)

  let a ← Blob.new (ByteArray.mk #[1, 2, 3])
  let b ← Blob.new (ByteArray.mk #[4, 5])
  check "contents" ((← a.contents).toList == [1, 2, 3])
  check "pos0" ((← a.getPosition) == 0 && (← b.getPosition) == 0)
  a.setPosition 2
  check "pos-a" ((← a.getPosition) == 2 && (← b.getPosition) == 0)
  b.setPosition 1
  check "pos-b" ((← a.getPosition) == 2 && (← b.getPosition) == 1)
  check "label0" ((← a.getLabel) == "")
  check "label-set" (isOk (← a.setLabel "hello"))
  check "label-a" ((← a.getLabel) == "hello" && (← b.getLabel) == "")
  check "label-err" (isErr (← a.setLabel "") "label must not be empty")
  check "label-kept" ((← a.getLabel) == "hello")
  check "max0" ((← Blob.getMaxSize) == 1024)
  check "max-set" (isOk (← Blob.setMaxSize 2048))
  check "max2048" ((← Blob.getMaxSize) == 2048)
  check "max-err" (isErr (← Blob.setMaxSize 0) "max size must be nonzero")
  check "max-kept" ((← Blob.getMaxSize) == 2048)
  a.drop
  b.drop

@[export lean_exports_runner_run] def run : Runner.Export.run := do
  let r ← (do
    try body
    catch e =>
      IO.eprintln s!"{e}"
      IO.Process.exit 1 : IO Unit).toBaseIO
  discard <| pure r
