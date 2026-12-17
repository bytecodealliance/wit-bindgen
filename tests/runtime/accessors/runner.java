//@ wasmtime-flags = '-Wcomponent-model-accessors'
package wit.worlds;

import wit.imports.test.accessors.I;

public class RunnerImpl {
    private static void check(boolean ok) {
        if (!ok) throw new AssertionError();
    }

    public static void run() {
        check(I.getCounter() == 0);
        I.setCounter(5);
        check(I.getCounter() == 5);
        I.setCounter(-1);
        check(I.getCounter() == -1);

        check(I.getReadOnly().equals("read only"));

        check(I.getBounded() == 0);
        check(I.setBounded(10).tag == 0);
        check(I.getBounded() == 10);
        check(I.setBounded(101).tag == 1);
        check(I.getBounded() == 10);

        try (var a = I.Blob.constructor(new byte[] {1, 2, 3}); var b = I.Blob.constructor(new byte[] {4, 5})) {
            check(a.contents().length == 3);
            check(a.getPosition() == 0 && b.getPosition() == 0);
            a.setPosition(2);
            check(a.getPosition() == 2 && b.getPosition() == 0);
            b.setPosition(1);
            check(a.getPosition() == 2 && b.getPosition() == 1);

            check(a.getLabel().isEmpty());
            check(a.setLabel("hello").tag == 0);
            check(a.getLabel().equals("hello"));
            check(b.getLabel().isEmpty());
            check(a.setLabel("").tag == 1);
            check(a.getLabel().equals("hello"));
        }

        check(I.Blob.getMaxSize() == 1024);
        check(I.Blob.setMaxSize(2048).tag == 0);
        check(I.Blob.getMaxSize() == 2048);
        check(I.Blob.setMaxSize(0).tag == 1);
        check(I.Blob.getMaxSize() == 2048);
    }
}
