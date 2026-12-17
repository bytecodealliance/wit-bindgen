//@ wasmtime-flags = ['-Wcomponent-model-async', '-Wcomponent-model-async-stackful']
package wit.worlds;

import wit.imports.my.test.I;
import wit.worlds.Runner.Result;

public class RunnerImpl {
    public static void run() {
        expect(I.unitOk().tag == Result.OK);
        Result<Runner.Tuple0, String> err = I.unitErr();
        expect(err.tag == Result.ERR && err.getErr().equals("unit"));
        Result<Integer, String> half = I.halve(8);
        expect(half.tag == Result.OK && half.getOk() == 4);
        half = I.halve(7);
        expect(half.tag == Result.ERR && half.getErr().equals("odd"));
    }

    private static void expect(boolean ok) {
        if (!ok) {
            throw new AssertionError();
        }
    }
}
