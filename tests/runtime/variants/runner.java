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
            expect(r.f0 instanceof ToTest.C1.A c && c.value() == 1);
            expect(r.f1 instanceof ToTest.C2.A c && c.value() == 2);
            expect(r.f2 instanceof ToTest.C3.A c && c.value() == 3);
            expect(r.f3 instanceof ToTest.C4.A c && c.value() == 4L);
            expect(r.f4 instanceof ToTest.C5.A c && c.value() == 5L);
            expect(r.f5 instanceof ToTest.C6.A c && c.value() == 6.0F);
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
            expect(r.f0 instanceof ToTest.C1.B c && c.value() == 1L);
            expect(r.f1 instanceof ToTest.C2.B c && c.value() == 2.0F);
            expect(r.f2 instanceof ToTest.C3.B c && c.value() == 3.0D);
            expect(r.f3 instanceof ToTest.C4.B c && c.value() == 4.0F);
            expect(r.f4 instanceof ToTest.C5.B c && c.value() == 5.0D);
            expect(r.f5 instanceof ToTest.C6.B c && c.value() == 6.0D);
        }

        {
            Tuple4<ToTest.Z1, ToTest.Z2, ToTest.Z3, ToTest.Z4> r =
                ToTest.variantZeros(new Tuple4<>(
                    ToTest.Z1.a(1),
                    ToTest.Z2.a(2L),
                    ToTest.Z3.a(3.0F),
                    ToTest.Z4.a(4.0D)
                ));
            expect(r.f0 instanceof ToTest.Z1.A c && c.value() == 1);
            expect(r.f1 instanceof ToTest.Z2.A c && c.value() == 2L);
            expect(r.f2 instanceof ToTest.Z3.A c && c.value() == 3.0F);
            expect(r.f3 instanceof ToTest.Z4.A c && c.value() == 4.0D);
        }
        {
            Tuple4<ToTest.Z1, ToTest.Z2, ToTest.Z3, ToTest.Z4> r =
                ToTest.variantZeros(new Tuple4<>(
                    ToTest.Z1.b(),
                    ToTest.Z2.b(),
                    ToTest.Z3.b(),
                    ToTest.Z4.b()
                ));
            expect(r.f0 instanceof ToTest.Z1.B);
            expect(r.f1 instanceof ToTest.Z2.B);
            expect(r.f2 instanceof ToTest.Z3.B);
            expect(r.f3 instanceof ToTest.Z4.B);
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
