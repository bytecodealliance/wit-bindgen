include!(env!("BINDINGS"));

use crate::exports::my::test::i::{Choice, Guest, GuestThing, Info, Numbers, Thing};
use wit_bindgen::FutureReader;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

static ALIVE: AtomicU32 = AtomicU32::new(0);
static STARTED: AtomicU32 = AtomicU32::new(0);

struct Component;

export!(Component);

struct MyThing(u32);

impl GuestThing for MyThing {
    fn new(v: u32) -> Self {
        ALIVE.fetch_add(1, Relaxed);
        Self(v)
    }
}

impl Drop for MyThing {
    fn drop(&mut self) {
        ALIVE.fetch_sub(1, Relaxed);
    }
}

impl Guest for Component {
    type Thing = MyThing;

    fn alive() -> u32 {
        ALIVE.load(Relaxed)
    }

    fn started() -> u32 {
        STARTED.load(Relaxed)
    }

    fn backpressure_set(x: bool) {
        if x {
            wit_bindgen::backpressure_inc();
        } else {
            wit_bindgen::backpressure_dec();
        }
    }

    async fn describe(
        name: String,
        things: Vec<Thing>,
        maybe: Option<Thing>,
        c: Choice,
        i: Info,
    ) -> String {
        STARTED.fetch_add(1, Relaxed);
        let v = |t: &Thing| t.get::<MyThing>().0;
        let Choice::Thing(c) = c else { unreachable!() };
        format!(
            "{name} {} {} {} {} {} {}",
            v(&things[0]),
            v(&things[1]),
            v(maybe.as_ref().unwrap()),
            v(&c),
            i.name,
            v(&i.thing)
        )
    }

    async fn simple() -> u32 {
        42
    }

    async fn make(v: u32) -> Thing {
        Thing::new(MyThing::new(v))
    }

    async fn many(
        n1: Numbers,
        n2: Numbers,
        n3: Numbers,
        n4: Numbers,
        t: Thing,
        f: FutureReader<u32>,
        x: u8,
    ) -> u64 {
        STARTED.fetch_add(1, Relaxed);
        drop(f);
        let sum = |n: Numbers| n.a + n.b as u64 + n.c.iter().map(|i| u64::from(*i)).sum::<u64>();
        sum(n1) + sum(n2) + sum(n3) + sum(n4) + u64::from(t.get::<MyThing>().0) + u64::from(x)
    }
}
