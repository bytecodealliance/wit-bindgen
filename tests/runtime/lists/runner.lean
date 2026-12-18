import Runner
open Runner.ToTest

def check (name : String) (ok : Bool) : IO Unit :=
  unless ok do throw (IO.userError s!"check failed: {name}")

def body : IO Unit := do
  emptyListParam ByteArray.empty
  emptyStringParam ""
  check "empty-list" ((← emptyListResult).size == 0)
  check "empty-string" ((← emptyStringResult) == "")
  listParam (ByteArray.mk #[1, 2, 3, 4])
  listParam2 "foo"
  listParam3 #["foo", "bar", "baz"]
  listParam4 #[#["foo", "bar"], #["baz"]]
  listParam5 #[(1, 2, 3), (4, 5, 6)]
  listParamLarge ((Array.range 1000).map fun i => s!"s{i}")
  check "result" ((← listResult).toList == [1, 2, 3, 4, 5])
  check "result2" ((← listResult2) == "hello!")
  check "result3" ((← listResult3) == #["hello,", "world!"])
  let (a, b) ← listMinmax8 (ByteArray.mk #[0, 255]) #[-128, 127]
  check "minmax8" (a.toList == [0, 255] && b == #[-128, 127])
  let r ← listMinmax16 #[0, 65535] #[-32768, 32767]
  check "minmax16" (r == (#[0, 65535], #[-32768, 32767]))
  let r ← listMinmax32 #[0, 0xFFFFFFFF] #[-2147483648, 2147483647]
  check "minmax32" (r == (#[0, 0xFFFFFFFF], #[-2147483648, 2147483647]))
  let r ← listMinmax64 #[0, 0xFFFFFFFFFFFFFFFF] #[-9223372036854775808, 9223372036854775807]
  check "minmax64" (r == (#[0, 0xFFFFFFFFFFFFFFFF], #[-9223372036854775808, 9223372036854775807]))
  let r ← listMinmaxFloat #[1.5, -2.5] #[1e300, -0.25]
  check "minmax-float" (r == (#[1.5, -2.5], #[1e300, -0.25]))
  check "roundtrip" ((← listRoundtrip (ByteArray.mk #[9, 8, 7])).toList == [9, 8, 7])
  check "string-roundtrip" ((← stringRoundtrip "héllo") == "héllo")
  let headers := #[("host", "example.com".toUTF8), ("empty", ByteArray.empty)]
  check "headers" ((← wasiHttpHeadersRoundtrip headers) == headers)
  discard allocatedBytes

@[export lean_exports_runner_run] def run : Runner.Export.run := do
  let r ← (do
    try body
    catch e =>
      IO.eprintln s!"{e}"
      IO.Process.exit 1 : IO Unit).toBaseIO
  discard <| pure r
