//@ wasmtime-flags = ['-Wcomponent-model-async', '-Wcomponent-model-async-stackful']
package wit.exports.a.b;

import wit.worlds.Test;

public class IImpl {
    public static void f() {
        if (!Test.Async.yieldBlocking()) {
            throw new AssertionError();
        }
    }
}
