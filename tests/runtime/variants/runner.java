package wit.worlds;

import java.util.Optional;
import wit.imports.test.variants.ToTest;
import wit.worlds.Runner.Result;
import wit.worlds.Runner.Tuple0;
import wit.worlds.Runner.Tuple3;
import wit.worlds.Runner.Tuple4;
import wit.worlds.Runner.Tuple6;

public class RunnerImpl {
    public static void run() {
        expect(ToTest.roundtripOption(Optional.of(1.0F)).get() == (byte) 1);
        expect(!ToTest.roundtripOption(Optional.empty()).isPresent());
        expect(ToTest.roundtripOption(Optional.of(2.0F)).get() == (byte) 2);

        {
            Result<Double, Byte> r = ToTest.roundtripResult(Result.ok(2));
            expect(r.tag == Result.OK && r.getOk() == 2.0D);
        }
        {
            Result<Double, Byte> r = ToTest.roundtripResult(Result.ok(4));
            expect(r.tag == Result.OK && r.getOk() == 4.0D);
        }
        {
            Result<Double, Byte> r = ToTest.roundtripResult(Result.err(5.3F));
            expect(r.tag == Result.ERR && r.getErr() == (byte) 5);
        }

        expect(ToTest.roundtripEnum(ToTest.E1.A) == ToTest.E1.A);
        expect(ToTest.roundtripEnum(ToTest.E1.B) == ToTest.E1.B);

        expect(!ToTest.invertBool(true));
        expect(ToTest.invertBool(false));

        {
            Tuple6<ToTest.C1, ToTest.C2, ToTest.C3, ToTest.C4, ToTest.C5, ToTest.C6> r =
                ToTest.variantCasts(new Tuple6<>(
                    ToTest.C1.a(1),
                    ToTest.C2.a(2),
                    ToTest.C3.a(3),
                    ToTest.C4.a(4L),
                    ToTest.C5.a(5L),
                    ToTest.C6.a(6.0F)
                ));
            expect(r.f0.tag == ToTest.C1.A && r.f0.getA() == 1);
            expect(r.f1.tag == ToTest.C2.A && r.f1.getA() == 2);
            expect(r.f2.tag == ToTest.C3.A && r.f2.getA() == 3);
            expect(r.f3.tag == ToTest.C4.A && r.f3.getA() == 4L);
            expect(r.f4.tag == ToTest.C5.A && r.f4.getA() == 5L);
            expect(r.f5.tag == ToTest.C6.A && r.f5.getA() == 6.0F);
        }
        {
            Tuple6<ToTest.C1, ToTest.C2, ToTest.C3, ToTest.C4, ToTest.C5, ToTest.C6> r =
                ToTest.variantCasts(new Tuple6<>(
                    ToTest.C1.b(1L),
                    ToTest.C2.b(2.0F),
                    ToTest.C3.b(3.0D),
                    ToTest.C4.b(4.0F),
                    ToTest.C5.b(5.0D),
                    ToTest.C6.b(6.0D)
                ));
            expect(r.f0.tag == ToTest.C1.B && r.f0.getB() == 1L);
            expect(r.f1.tag == ToTest.C2.B && r.f1.getB() == 2.0F);
            expect(r.f2.tag == ToTest.C3.B && r.f2.getB() == 3.0D);
            expect(r.f3.tag == ToTest.C4.B && r.f3.getB() == 4.0F);
            expect(r.f4.tag == ToTest.C5.B && r.f4.getB() == 5.0D);
            expect(r.f5.tag == ToTest.C6.B && r.f5.getB() == 6.0D);
        }

        {
            Tuple4<ToTest.Z1, ToTest.Z2, ToTest.Z3, ToTest.Z4> r =
                ToTest.variantZeros(new Tuple4<>(
                    ToTest.Z1.a(1),
                    ToTest.Z2.a(2L),
                    ToTest.Z3.a(3.0F),
                    ToTest.Z4.a(4.0D)
                ));
            expect(r.f0.tag == ToTest.Z1.A && r.f0.getA() == 1);
            expect(r.f1.tag == ToTest.Z2.A && r.f1.getA() == 2L);
            expect(r.f2.tag == ToTest.Z3.A && r.f2.getA() == 3.0F);
            expect(r.f3.tag == ToTest.Z4.A && r.f3.getA() == 4.0D);
        }
        {
            Tuple4<ToTest.Z1, ToTest.Z2, ToTest.Z3, ToTest.Z4> r =
                ToTest.variantZeros(new Tuple4<>(
                    ToTest.Z1.b(),
                    ToTest.Z2.b(),
                    ToTest.Z3.b(),
                    ToTest.Z4.b()
                ));
            expect(r.f0.tag == ToTest.Z1.B);
            expect(r.f1.tag == ToTest.Z2.B);
            expect(r.f2.tag == ToTest.Z3.B);
            expect(r.f3.tag == ToTest.Z4.B);
        }

        ToTest.variantTypedefs(Optional.empty(), false, Result.err(Tuple0.INSTANCE));

        {
            Tuple3<Boolean, Result<Tuple0, Tuple0>, ToTest.MyErrno> r =
                ToTest.variantEnums(true, Result.ok(Tuple0.INSTANCE), ToTest.MyErrno.SUCCESS);
            expect(r.f0);
            expect(r.f1.tag == Result.OK);
            expect(r.f2 == ToTest.MyErrno.SUCCESS);
        }
    }

    private static void expect(boolean v) {
        if (!v) {
            throw new AssertionError();
        }
    }
}
