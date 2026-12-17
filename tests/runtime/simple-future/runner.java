//@ wasmtime-flags = ['-Wcomponent-model-async', '-Wcomponent-model-async-stackful']
package wit.worlds;

import wit.imports.my.test.I;

public class RunnerImpl {
    public static void run() {
        var pair = Runner.FutureOfTuple0.INSTANCE.create();
        var write = pair.writer().startWrite(new Runner.Tuple0());
        I.readFuture(pair.reader());
        if (!write.await()) throw new AssertionError("write failed");

        pair = Runner.FutureOfTuple0.INSTANCE.create();
        write = pair.writer().startWrite(new Runner.Tuple0());
        I.dropFuture(pair.reader());
        if (write.await()) throw new AssertionError("write should fail");
    }
}
