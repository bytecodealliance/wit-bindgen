package wit.worlds;

import wit.imports.Exports;
import wit.imports.Exports.KebabCase;
import wit.imports.Exports.X;
import wit.imports.Exports.Z;

public class RunnerImpl {
    public static void run() {
        Exports.testImports();

        X x = X.constructor(5);
        expect(x.getA() == 5);
        x.setA(10);
        expect(x.getA() == 10);
        Z z1 = Z.constructor(10);
        expect(z1.getA() == 10);
        Z z2 = Z.constructor(20);
        expect(z2.getA() == 20);

        X xadd = X.add(x, 5);
        expect(xadd.getA() == 15);

        Z zadd = Exports.add(z1, z2);
        expect(zadd.getA() == 30);

        int start = Z.numDropped();

        z1.close();
        z2.close();

        Exports.consume(xadd);

        int end = Z.numDropped();
        if (start != 0) {
            expect(end == start + 2);
        }

        KebabCase k = KebabCase.constructor(7);
        expect(KebabCase.takeOwned(k) == 7);
    }

    private static void expect(boolean v) {
        if (!v) {
            throw new AssertionError();
        }
    }
}
