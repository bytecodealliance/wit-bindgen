include!(env!("BINDINGS"));

use exports::test::moonbit_canonical_list_borrows::lists::{Guest, NestedLists};

struct Component;

export!(Component);

impl Guest for Component {
    fn check(
        bytes: Vec<u8>,
        unsigned_shorts: Vec<u16>,
        signed_shorts: Vec<i16>,
        words: Vec<u32>,
        nested: NestedLists,
    ) {
        assert_eq!(bytes, [1, 2, 3, 4]);
        assert_eq!(unsigned_shorts, [100, u16::MAX]);
        assert_eq!(signed_shorts, [-10, 20]);
        assert_eq!(words, [10, 20, 30]);
        assert_eq!(nested.bytes, [5, 6, 7]);
        assert_eq!(nested.unsigned_shorts, [300, 400]);
        assert_eq!(nested.signed_shorts, [-30, 40]);
        assert_eq!(nested.booleans, [false, true, false]);
    }
}
