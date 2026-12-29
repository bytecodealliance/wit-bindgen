include!(env!("BINDINGS"));

use crate::exports::test::resource_borrow_import::things::{Guest, GuestThing};
use std::sync::atomic::{AtomicU32, Ordering};

static ALIVE: AtomicU32 = AtomicU32::new(0);

struct Component;

export!(Component);

impl Guest for Component {
    type Thing = MyThing;

    fn alive() -> u32 {
        ALIVE.load(Ordering::Relaxed)
    }
}

pub struct MyThing(u32);

impl GuestThing for MyThing {
    fn new(v: u32) -> Self {
        ALIVE.fetch_add(1, Ordering::Relaxed);
        Self(v)
    }

    fn get(&self) -> u32 {
        self.0
    }
}

impl Drop for MyThing {
    fn drop(&mut self) {
        ALIVE.fetch_sub(1, Ordering::Relaxed);
    }
}
