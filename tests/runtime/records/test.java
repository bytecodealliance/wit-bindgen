package wit.exports.test.records;

import wit.worlds.Test.Tuple1;
import wit.worlds.Test.Tuple2;
import wit.worlds.Test.Tuple3;

public class ToTestImpl {
    public static Tuple2<Byte, Short> multipleResults() {
        return new Tuple2<>((byte) 4, (short) 5);
    }

    public static Tuple2<Integer, Byte> swapTuple(Tuple2<Byte, Integer> a) {
        return new Tuple2<>(a.f1, a.f0);
    }

    public static ToTest.F1 roundtripFlags1(ToTest.F1 a) {
        return a;
    }

    public static ToTest.F2 roundtripFlags2(ToTest.F2 a) {
        return a;
    }

    public static Tuple3<ToTest.Flag8, ToTest.Flag16, ToTest.Flag32> roundtripFlags3(
        ToTest.Flag8 a,
        ToTest.Flag16 b,
        ToTest.Flag32 c
    ) {
        return new Tuple3<>(a, b, c);
    }

    public static ToTest.R1 roundtripRecord1(ToTest.R1 a) {
        return a;
    }

    public static Tuple1<Byte> tuple1(Tuple1<Byte> a) {
        return a;
    }
}
