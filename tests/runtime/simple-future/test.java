//@ wasmtime-flags = ['-Wcomponent-model-async', '-Wcomponent-model-async-stackful']
package wit.exports.my.test;

import wit.worlds.Test;

public class IImpl {
    public static void readFuture(Test.FutureReader<Test.Tuple0> x) {
        x.read();
    }

    public static void dropFuture(Test.FutureReader<Test.Tuple0> x) {
        x.close();
    }
}
