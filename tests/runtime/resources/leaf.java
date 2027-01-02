package wit.exports;

import wit.exports.Imports.Y;

public class ImportsImpl {
    private static final class MyY extends Y {
        int a;

        MyY(int a) {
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

    public static Y yConstructor(int a) {
        return new MyY(a);
    }

    public static Y yAdd(Y y, int a) {
        return new MyY(y.getA() + a);
    }
}
