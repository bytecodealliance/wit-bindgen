package wit.worlds;

import wit.imports.test.records.ToTest;
import wit.worlds.Runner.Tuple1;
import wit.worlds.Runner.Tuple2;
import wit.worlds.Runner.Tuple3;

public class RunnerImpl {
    public static void run() {
        {
            Tuple2<Byte, Short> results = ToTest.multipleResults();
            expect(results.f0 == (byte) 4);
            expect(results.f1 == (short) 5);
        }

        {
            Tuple2<Integer, Byte> results = ToTest.swapTuple(new Tuple2<>((byte) 1, 2));
            expect(results.f0 == 2);
            expect(results.f1 == (byte) 1);
        }

        expect(ToTest.roundtripFlags1(ToTest.F1.A).value == ToTest.F1.A.value);
        expect(ToTest.roundtripFlags1(new ToTest.F1((byte) 0)).value == 0);
        expect(ToTest.roundtripFlags1(ToTest.F1.B).value == ToTest.F1.B.value);
        expect(ToTest.roundtripFlags1(new ToTest.F1((byte) (ToTest.F1.A.value | ToTest.F1.B.value))).value == (ToTest.F1.A.value | ToTest.F1.B.value));

        expect(ToTest.roundtripFlags2(ToTest.F2.C).value == ToTest.F2.C.value);
        expect(ToTest.roundtripFlags2(new ToTest.F2((byte) 0)).value == 0);
        expect(ToTest.roundtripFlags2(ToTest.F2.D).value == ToTest.F2.D.value);
        expect(ToTest.roundtripFlags2(new ToTest.F2((byte) (ToTest.F2.C.value | ToTest.F2.E.value))).value == (ToTest.F2.C.value | ToTest.F2.E.value));

        {
            Tuple3<ToTest.Flag8, ToTest.Flag16, ToTest.Flag32> results = ToTest.roundtripFlags3(
                ToTest.Flag8.B0,
                ToTest.Flag16.B1,
                ToTest.Flag32.B2
            );
            expect(results.f0.value == ToTest.Flag8.B0.value);
            expect(results.f1.value == ToTest.Flag16.B1.value);
            expect(results.f2.value == ToTest.Flag32.B2.value);
        }

        {
            ToTest.R1 r = ToTest.roundtripRecord1(new ToTest.R1((byte) 8, new ToTest.F1((byte) 0)));
            expect(r.a() == (byte) 8);
            expect(r.b().value == 0);
        }

        {
            ToTest.R1 r = ToTest.roundtripRecord1(
                new ToTest.R1((byte) 0, new ToTest.F1((byte) (ToTest.F1.A.value | ToTest.F1.B.value)))
            );
            expect(r.a() == (byte) 0);
            expect(r.b().value == (ToTest.F1.A.value | ToTest.F1.B.value));
        }

        expect(ToTest.tuple1(new Tuple1<>((byte) 1)).f0 == (byte) 1);
    }

    private static void expect(boolean v) {
        if (!v) {
            throw new AssertionError();
        }
    }
}
