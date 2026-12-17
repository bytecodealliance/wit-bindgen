//@ wasmtime-flags = '-Wcomponent-model-error-context'
package wit.exports.my.test;

import wit.worlds.Test;
import wit.exports.my.test.I;

public class IImpl {
    public static Test.ErrorContext make(String message) {
        return Test.ErrorContext.create(message);
    }

    public static String message(I.Context e) {
        return e.value().debugMessage();
    }
}
