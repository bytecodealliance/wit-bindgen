//@ [lang]
//@ path = 'gen/interface/test/numbers/numbers/stub.mbt'

///|
pub fn roundtrip_u8(a : Byte) -> Byte {
  a
}

///|
pub fn roundtrip_s8(a : Int32) -> Int32 {
  a
}

///|
pub fn roundtrip_u16(a : UInt16) -> UInt16 {
  a
}

///|
pub fn roundtrip_s16(a : Int16) -> Int16 {
  a
}

///|
pub fn roundtrip_u32(a : UInt32) -> UInt32 {
  a
}

///|
pub fn roundtrip_s32(a : Int32) -> Int32 {
  a
}

///|
pub fn roundtrip_u64(a : UInt64) -> UInt64 {
  a
}

///|
pub fn roundtrip_s64(a : Int64) -> Int64 {
  a
}

///|
pub fn roundtrip_f32(a : Float) -> Float {
  a
}

///|
pub fn roundtrip_f64(a : Double) -> Double {
  a
}

///|
pub fn roundtrip_char(a : Char) -> Char {
  a
}

///|
let global_ref : Ref[UInt32] = { val: 0U }

///|
pub fn set_scalar(a : UInt32) -> Unit {
  global_ref.val = a
}

///|
pub fn get_scalar() -> UInt32 {
  global_ref.val
}
