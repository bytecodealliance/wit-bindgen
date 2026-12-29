//@ wasmtime-flags = '-Wcomponent-model-async'

include!(env!("BINDINGS"));

use crate::my::test::i::*;
use futures::task::noop_waker_ref;
use std::future::Future;
use std::pin::Pin;
use std::task::Context;

struct Component;

export!(Component);

type Call = Pin<Box<dyn Future<Output = String>>>;

fn call(name: &str) -> Call {
    let name = name.to_string();
    Box::pin(async move {
        describe(
            name,
            vec![Thing::new(1), Thing::new(2)],
            Some(Thing::new(3)),
            Choice::Thing(Thing::new(4)),
            Info {
                name: "info".to_string(),
                thing: Thing::new(5),
            },
        )
        .await
    })
}

fn poll(call: &mut Call) {
    assert!(call
        .as_mut()
        .poll(&mut Context::from_waker(noop_waker_ref()))
        .is_pending());
}

impl Guest for Component {
    async fn run() {
        assert_eq!(call("direct").await, "direct 1 2 3 4 info 5");
        assert_eq!((started(), alive()), (1, 0));

        // delayed, but not cancelled
        backpressure_set(true);
        let mut first = call("first");
        let mut second = call("second");
        let mut other = Box::pin(simple());
        poll(&mut first);
        poll(&mut second);
        assert!(other
            .as_mut()
            .poll(&mut Context::from_waker(noop_waker_ref()))
            .is_pending());
        assert_eq!((started(), alive()), (1, 10));
        backpressure_set(false);
        assert_eq!(second.await, "second 1 2 3 4 info 5");
        assert_eq!(first.await, "first 1 2 3 4 info 5");
        assert_eq!(other.await, 42);
        assert_eq!((started(), alive()), (3, 0));

        // cancelled before it was started, in the middle of the others
        backpressure_set(true);
        let mut first = call("first");
        let mut second = call("second");
        let mut third = call("third");
        poll(&mut first);
        poll(&mut second);
        poll(&mut third);
        assert_eq!(alive(), 15);
        drop(second);
        assert_eq!((started(), alive()), (3, 10));
        backpressure_set(false);
        assert_eq!(first.await, "first 1 2 3 4 info 5");
        assert_eq!(third.await, "third 1 2 3 4 info 5");
        assert_eq!((started(), alive()), (5, 0));
    }
}
