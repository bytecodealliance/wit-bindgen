package wit.exports;

import wit.exports.Exports.KebabCase;
import wit.exports.Exports.X;
import wit.exports.Exports.Z;
import wit.imports.Imports.Y;
import wit.worlds.Resources.Result;
import wit.worlds.Resources.Tuple0;

public class ExportsImpl {
    private static int numDroppedZs = 0;

    private static final class MyX extends X {
        int a;

        MyX(int a) {
            this.a = a;
        }

        @Override
        public int getA() {
            return a;
        }

        @Override
        public void setA(int a) {
            this.a = a;
        }
    }

    private static final class MyZ extends Z {
        final int a;

        MyZ(int a) {
            this.a = a;
        }

        @Override
        public int getA() {
            return a;
        }

        @Override
        protected void onDrop() {
            numDroppedZs++;
        }
    }

    private static final class MyKebabCase extends KebabCase {
        final int a;

        MyKebabCase(int a) {
            this.a = a;
        }

        @Override
        public int getA() {
            return a;
        }
    }

    public static X xConstructor(int a) {
        return new MyX(a);
    }

    public static X xAdd(X x, int a) {
        x.setA(x.getA() + a);
        return x;
    }

    public static Z zConstructor(int a) {
        return new MyZ(a);
    }

    public static int zNumDropped() {
        return numDroppedZs + 1;
    }

    public static Z add(Z a, Z b) {
        return new MyZ(a.getA() + b.getA());
    }

    public static void consume(X x) {
        x.close();
    }

    public static KebabCase kebabCaseConstructor(int a) {
        return new MyKebabCase(a);
    }

    public static int kebabCaseTakeOwned(KebabCase k) {
        return k.getA();
    }

    public static Result<Tuple0, String> testImports() {
        Y y = Y.constructor(10);
        expect(y.getA() == 10);
        y.setA(20);
        expect(y.getA() == 20);
        Y y2 = Y.add(y, 20);
        expect(y2.getA() == 40);

        Y y1 = Y.constructor(1);
        y2 = Y.constructor(2);
        expect(y1.getA() == 1);
        expect(y2.getA() == 2);
        y1.setA(10);
        y2.setA(20);
        expect(y1.getA() == 10);
        expect(y2.getA() == 20);
        Y y3 = Y.add(y1, 20);
        Y y4 = Y.add(y2, 30);
        expect(y3.getA() == 30);
        expect(y4.getA() == 50);
        return Result.ok(new Tuple0());
    }

    private static void expect(boolean v) {
        if (!v) {
            throw new AssertionError();
        }
    }
}
