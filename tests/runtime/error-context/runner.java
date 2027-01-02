//@ wasmtime-flags = '-Wcomponent-model-error-context'
package wit.worlds;

import wit.imports.my.test.I;

public class RunnerImpl {
    public static void run() {
        var e = new I.Context(I.make("hello"));
        String out = I.message(e);
        if (out.isEmpty()) throw new AssertionError("empty debug message");
    }
}
