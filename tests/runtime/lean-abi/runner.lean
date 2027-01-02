--@ wasmtime-flags = '-Wcomponent-model-map,component-model-fixed-length-lists'
import Runner
open Runner.Types

def body : IO Unit := do
  let m : Mixed := {
    tiny := 255, name := "left", big := 0xFEDCBA9876543210,
    medium := 65535, real := -3.25, other := "right", word := 0xFFFFFFFF,
    shortReal := 1.5, signed := -128, wrapped := ⟨0x8000000000000001⟩
  }
  unless ← checkMixed m do throw (IO.userError "mixed lowering")
  let v ← makeMixed
  unless v == m do throw (IO.userError "mixed lifting")
  let b : Boxed := {
    a := some 255, b := some 65535, c := some 0xFFFFFFFF,
    d := some 0xFFFFFFFFFFFFFFFF, e := some (-0.0),
    f := some (Float.ofBits 0x7FF8000000000042)
  }
  unless ← checkBoxed b do throw (IO.userError "scalar boxing")
  let v ← makeBoxed
  unless v.a == b.a && v.b == b.b && v.c == b.c && v.d == b.d &&
      v.e.any (fun x => x.toBits == 0x80000000) &&
      v.f.any Float.isNaN do
    throw (IO.userError "scalar unboxing")
  let expected : Collections := {
    bytes := ⟨#[0, 255, 1, 128]⟩,
    signed := #[-128, 0, 127],
    switches := #[true, false, false],
    fixed := #v[255, 0, 128],
    rows := #[⟨65535, some 0xFFFFFFFFFFFFFFFF⟩, ⟨7, none⟩],
    groups := #[("present", #[some 0xFFFFFFFFFFFFFFFF, none, some 0x8000000000000001]),
                ("empty", #[])],
    matrix := #[#[0, 65535], #[], #[7]]
  }
  unless ← checkCollections expected do throw (IO.userError "nested collections lowering")
  unless (← makeCollections) == expected do throw (IO.userError "nested collections lifting")

@[export lean_exports_runner_run] def run : Runner.Export.run := do
  discard <| (do
    try body
    catch e =>
      IO.eprintln s!"{e}"
      IO.Process.exit 1 : IO Unit).toBaseIO
