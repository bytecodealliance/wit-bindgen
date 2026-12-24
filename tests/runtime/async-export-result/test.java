//@ wasmtime-flags = ['-Wcomponent-model-async', '-Wcomponent-model-async-stackful']
package wit.exports.my.test;

import wit.worlds.Test.Result;
import wit.worlds.Test.Tuple0;

public class IImpl {
    public static Result<Tuple0, Tuple0> unitOk() {
        return Result.ok(Tuple0.INSTANCE);
    }

    public static Result<Tuple0, String> unitErr() {
        return Result.err("unit");
    }

    public static Result<Integer, String> halve(int x) {
        if (x % 2 != 0) {
            return Result.err("odd");
        }
        return Result.ok(x / 2);
    }
}
