--@ wasmtime-flags = '-Wcomponent-model-map'
import Runner
open Runner.ToTest

def check (name : String) (ok : Bool) : IO Unit :=
  unless ok do throw (IO.userError s!"check failed: {name}")

def body : IO Unit := do
  let names : NamesById := #[(1, "uno"), (2, "two")]
  let ids ← namedRoundtrip names
  check "named" (ids == #[("uno", 1), ("two", 2)])
  let bytes : BytesByName := #[("hello", "world".toUTF8), ("bin", ByteArray.mk #[0, 1, 2])]
  check "bytes" ((← bytesRoundtrip bytes) == bytes)
  check "empty" ((← emptyRoundtrip #[]).size == 0)
  let opts := #[("some", some (42 : UInt32)), ("none", none)]
  check "option" ((← optionRoundtrip opts) == opts)
  let rec_ : LabeledEntry := ⟨"test-label", #[(10, "ten"), (20, "twenty")]⟩
  check "record" ((← recordRoundtrip rec_) == rec_)
  check "inline" ((← inlineRoundtrip #[(7, "seven")]) == #[("seven", 7)])
  let nested := #[("group-a", #[((1 : UInt32), "a"), (2, "b")]), ("group-b", #[(3, "c")])]
  check "nested" ((← nestedRoundtrip nested) == nested)
  check "variant-map" ((← variantRoundtrip (.asMap names)) == .asMap names)
  check "variant-str" ((← variantRoundtrip (.asString "s")) == .asString "s")
  match ← resultRoundtrip (.ok names) with
  | .ok v => check "result-ok" (v == names)
  | .error _ => check "result-ok" false
  match ← resultRoundtrip (.error "bad") with
  | .error e => check "result-err" (e == "bad")
  | .ok _ => check "result-err" false
  let t : NamesById × UInt64 := (#[(7, "seven")], 42)
  check "tuple" ((← tupleRoundtrip t) == t)
  let big : NamesById := (Array.range 100).map fun i => (i.toUInt32, s!"n{i}")
  check "large" ((← largeRoundtrip big) == big)
  check "single" ((← singleEntryRoundtrip #[(5, "five")]) == #[(5, "five")])
  let (i2, b2) ← multiParamRoundtrip names #[("k", "v".toUTF8)]
  check "multi" (i2 == ids && b2 == #[("k", "v".toUTF8)])

@[export lean_exports_runner_run] def run : Runner.Export.run := do
  let r ← (do
    try body
    catch e =>
      IO.eprintln s!"{e}"
      IO.Process.exit 1 : IO Unit).toBaseIO
  discard <| pure r

