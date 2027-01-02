--@ wasmtime-flags = '-Wcomponent-model-fixed-length-lists'
import Runner
open Runner.ToTest

def check (name : String) (ok : Bool) : IO Unit :=
  unless ok do throw (IO.userError s!"check failed: {name}")

def body : IO Unit := do
  listParam #v[1, 2, 3, 4]
  listParam2 #v[#v[1, 2], #v[3, 4]]
  listParam3 (Vector.ofFn (n := 20) fun i =>
    let v : Int32 := Int32.ofInt (i.val + 1 : Nat)
    if i.val % 2 == 0 then -v else v)
  check "result" ((← listResult) == #v[48, 49, 65, 66, 97, 98, 128, 255])
  let r ← listMinmax16 #v[0, 1024, 32768, 65535] #v[1, 2048, -32767, -2]
  check "minmax16" (r == (#v[0, 1024, 32768, 65535], #v[1, 2048, -32767, -2]))
  let r ← listMinmaxFloat #v[2.0, -42.0] #v[0.25, -0.125]
  check "minmax-float" (r == (#v[2.0, -42.0], #v[0.25, -0.125]))
  let a : Vector UInt8 12 := #v[97, 98, 99, 100, 0, 1, 2, 3, 65, 66, 89, 90]
  check "roundtrip" ((← listRoundtrip a) == a)
  let a : Vector (Vector UInt32 2) 2 := #v[#v[1, 5], #v[42, 1000000]]
  let b : Vector (Vector Int32 2) 2 := #v[#v[-1, 3], #v[-2000000, 4711]]
  check "nested" ((← nestedRoundtrip a b) == (a, b))
  let c : Vector (Vector Int32 4) 4 :=
    #v[#v[-1, 3, -2, 4], #v[-2000000, 4711, 99999, -5], #v[-6, 7, 8, -9], #v[50, -5, 500, -5000]]
  check "large" ((← largeRoundtrip a c) == (a, c))
  let n : Vector Nested 2 := #v[{ l := #v[1, -1] }, { l := #v[2, -2] }]
  let r ← nightmareOnCpp n
  check "nightmare" (r.map (·.l) == n.map (·.l))

@[export lean_exports_runner_run] def run : Runner.Export.run := do
  let r ← (do
    try body
    catch e =>
      IO.eprintln s!"{e}"
      IO.Process.exit 1 : IO Unit).toBaseIO
  discard <| pure r
