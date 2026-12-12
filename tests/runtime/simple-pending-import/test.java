//@ wasmtime-flags = ['-Wcomponent-model-async', '-Wcomponent-model-async-stackful']
package wit.exports.a.b;

import wit.worlds.Test;

public class IImpl {
    public static void f() {
        for (int i = 0; i < 10; i++) {
            Test.Async.yieldBlocking();
        }
    }
}
