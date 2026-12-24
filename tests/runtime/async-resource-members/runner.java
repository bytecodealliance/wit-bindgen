//@ wasmtime-flags = ['-Wcomponent-model-async', '-Wcomponent-model-async-stackful']
package wit.worlds;

import java.util.List;
import wit.imports.my.test.I.R;

public class RunnerImpl {
    private static void check(boolean ok) {
        if (!ok) throw new AssertionError();
    }

    public static void run() {
        try (R a = R.constructor(3); R b = R.make(5)) {
            check(a.value() == 3);
            check(b.value() == 10);
            check(a.add(4) == 7);
            check(R.sum(a, b) == 17);

            var first = a.addAsync(1);
            var second = b.valueAsync();
            Runner.Async.waitAll(List.of(first, second));
            check(first.await() == 8);
            check(second.await() == 10);

            var sum = R.sumAsync(a, b);
            check(sum.await() == 18);
        }
    }
}
