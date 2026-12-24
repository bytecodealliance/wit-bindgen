//@ wasmtime-flags = ['-Wcomponent-model-async', '-Wcomponent-model-async-stackful']
package wit.exports.my.test;

import java.util.List;
import wit.worlds.Test;

public class IImpl {
    public static void readStream(Test.StreamReader<Byte> x) {
        int[] sizes = {1, 2, 1, 1};
        byte next = 0;
        for (int size : sizes) {
            List<Byte> items = x.read(size).orElseThrow();
            if (items.size() != size) throw new AssertionError("short read");
            for (byte b : items) {
                if (b != next++) throw new AssertionError("wrong item");
            }
        }
        x.close();
    }
}
