//@ wasmtime-flags = ['-Wcomponent-model-async', '-Wcomponent-model-async-stackful']
package wit.worlds;

import wit.imports.a.b.I;

public class RunnerImpl {
    public static void run() {
        I.f();
    }
}
