include!(env!("BINDINGS"));

use crate::test::resource_borrow_import::things::{Thing, alive};
use crate::test::resource_borrow_import::user::{self, Pair};

struct Component;

export!(Component);

impl Guest for Component {
    async fn run() {
        {
            let a = Thing::new(11);
            let b = Thing::new(22);
            // repeated to notice handles which were dropped by the callee
            for _ in 0..2 {
                assert_eq!(user::one(&a), 11);
                assert_eq!(user::two(&Pair { a: &a, b: &b }), 1122);
                assert_eq!(user::maybe(Some(&b)), 22);
                assert_eq!(user::maybe(None), 0);
                assert_eq!(user::sum(&a, &b).get(), 33);
                assert_eq!(user::later(&a).await, 11);
                assert_eq!(alive(), 2);
            }
        }
        assert_eq!(alive(), 0);
    }
}
