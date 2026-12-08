--@ wasmtime-flags = '-Wcomponent-model-map,component-model-fixed-length-lists'
import Test
open Test.Types

@[export lean_exports_test_lean_abi_types_check_mixed]
def checkMixed : Export.checkMixed := fun v => pure (
  v.tiny == 255 && v.name == "left" && v.big == 0xFEDCBA9876543210 &&
  v.medium == 65535 && v.real == -3.25 && v.other == "right" &&
  v.word == 0xFFFFFFFF && v.shortReal == 1.5 && v.signed == -128 &&
  v.wrapped.value == 0x8000000000000001)

@[export lean_exports_test_lean_abi_types_make_mixed]
def makeMixed : Export.makeMixed := pure {
  tiny := 255, name := "left", big := 0xFEDCBA9876543210,
  medium := 65535, real := -3.25, other := "right", word := 0xFFFFFFFF,
  shortReal := 1.5, signed := -128, wrapped := ⟨0x8000000000000001⟩
}

@[export lean_exports_test_lean_abi_types_check_boxed]
def checkBoxed : Export.checkBoxed := fun v => pure (
  v.a == some 255 && v.b == some 65535 && v.c == some 0xFFFFFFFF &&
  v.d == some 0xFFFFFFFFFFFFFFFF &&
  v.e.any (fun x => x.toBits == 0x80000000) &&
  v.f.any Float.isNaN)

@[export lean_exports_test_lean_abi_types_make_boxed]
def makeBoxed : Export.makeBoxed := pure {
  a := some 255, b := some 65535, c := some 0xFFFFFFFF,
  d := some 0xFFFFFFFFFFFFFFFF, e := some (-0.0),
  f := some (Float.ofBits 0x7FF8000000000042)
}

def collections : Collections := {
  bytes := ⟨#[0, 255, 1, 128]⟩,
  signed := #[-128, 0, 127],
  switches := #[true, false, false],
  fixed := #v[255, 0, 128],
  rows := #[⟨65535, some 0xFFFFFFFFFFFFFFFF⟩, ⟨7, none⟩],
  groups := #[("present", #[some 0xFFFFFFFFFFFFFFFF, none, some 0x8000000000000001]),
              ("empty", #[])],
  matrix := #[#[0, 65535], #[], #[7]]
}

@[export lean_exports_test_lean_abi_types_check_collections]
def checkCollections : Export.checkCollections := fun v => pure (v == collections)

@[export lean_exports_test_lean_abi_types_make_collections]
def makeCollections : Export.makeCollections := pure collections
