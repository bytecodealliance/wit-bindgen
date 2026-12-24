package wit.exports.test.variants;

import java.util.Optional;
import wit.worlds.Test.Result;
import wit.worlds.Test.Tuple0;
import wit.worlds.Test.Tuple3;
import wit.worlds.Test.Tuple4;
import wit.worlds.Test.Tuple6;

public class ToTestImpl {
    public static Optional<Byte> roundtripOption(Optional<Float> a) {
        return a.map(v -> (byte) (float) v);
    }

    public static Result<Double, Byte> roundtripResult(Result<Integer, Float> a) {
        return a.tag == Result.OK
            ? Result.ok((double) (int) a.getOk())
            : Result.err((byte) (float) a.getErr());
    }

    public static ToTest.E1 roundtripEnum(ToTest.E1 a) {
        return a;
    }

    public static boolean invertBool(boolean a) {
        return !a;
    }

    public static Tuple6<ToTest.C1, ToTest.C2, ToTest.C3, ToTest.C4, ToTest.C5, ToTest.C6> variantCasts(
        Tuple6<ToTest.C1, ToTest.C2, ToTest.C3, ToTest.C4, ToTest.C5, ToTest.C6> a
    ) {
        return a;
    }

    public static Tuple4<ToTest.Z1, ToTest.Z2, ToTest.Z3, ToTest.Z4> variantZeros(
        Tuple4<ToTest.Z1, ToTest.Z2, ToTest.Z3, ToTest.Z4> a
    ) {
        return a;
    }

    public static void variantTypedefs(Optional<Integer> a, boolean b, Result<Integer, Tuple0> c) {
    }

    public static Tuple3<Boolean, Result<Tuple0, Tuple0>, ToTest.MyErrno> variantEnums(
        boolean a,
        Result<Tuple0, Tuple0> b,
        ToTest.MyErrno c
    ) {
        return new Tuple3<>(a, b, c);
    }
}
