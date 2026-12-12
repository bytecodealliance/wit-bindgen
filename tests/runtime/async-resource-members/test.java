//@ wasmtime-flags = ['-Wcomponent-model-async', '-Wcomponent-model-async-stackful']
package wit.exports.my.test;

import wit.exports.my.test.I.R;

public class IImpl {
    private static final class MyR extends R {
        int value;

        MyR(int value) {
            this.value = value;
        }

        @Override
        public int value() {
            return value;
        }

        @Override
        public int add(int n) {
            value += n;
            return value;
        }
    }

    public static R rConstructor(int v) {
        return new MyR(v);
    }

    public static R rMake(int v) {
        return new MyR(v * 2);
    }

    public static int rSum(R a, R b) {
        return a.value() + b.value();
    }
}
