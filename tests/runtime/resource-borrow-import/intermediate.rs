include!(env!("BINDINGS"));

use crate::exports::test::resource_borrow_import::user::{Guest, Pair, Thing};

struct Component;

export!(Component);

impl Guest for Component {
    fn one(a: &Thing) -> u32 {
        a.get()
    }

    fn two(p: Pair<'_>) -> u32 {
        p.a.get() * 100 + p.b.get()
    }

    fn maybe(a: Option<&Thing>) -> u32 {
        a.map_or(0, |a| a.get())
    }

    fn sum(a: &Thing, b: &Thing) -> Thing {
        Thing::new(a.get() + b.get())
    }

    async fn later(a: &Thing) -> u32 {
        wit_bindgen::yield_async().await;
        a.get()
    }
}
