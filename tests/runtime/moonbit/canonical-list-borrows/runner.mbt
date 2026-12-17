//@ [lang]
//@ path = 'gen/world/runner/stub.mbt'
//@ pkg_config = '''
//@ import {
//@   "test/moonbit-canonical-list-borrows/interface/test/moonbit-canonical-list-borrows/lists",
//@ }
//@ '''

///|
pub fn run() -> Unit {
  let bytes : FixedArray[Byte] = [1, 2, 3, 4]
  let unsigned_shorts : FixedArray[UInt16] = [100, 65535]
  let signed_shorts : FixedArray[Int16] = [-10, 20]
  let words : FixedArray[UInt32] = [10, 20, 30]
  let nested = @lists.NestedLists::{
    bytes: [5, 6, 7],
    unsigned_shorts: [300, 400],
    signed_shorts: [-30, 40],
    booleans: [false, true, false],
  }
  // Both the direct arguments and the record fields must survive the first call.
  @lists.check(bytes, unsigned_shorts, signed_shorts, words, nested)
  @lists.check(bytes, unsigned_shorts, signed_shorts, words, nested)
}
