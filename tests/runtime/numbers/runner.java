package wit.worlds;

import wit.imports.test.numbers.Numbers;

public class RunnerImpl {
    public static void run() {
        expect(Numbers.roundtripU8((byte) 1) == (byte) 1);
        expect(Numbers.roundtripU8((byte) 0) == (byte) 0);
        expect(Numbers.roundtripU8((byte) 0xff) == (byte) 0xff);

        expect(Numbers.roundtripS8((byte) 1) == (byte) 1);
        expect(Numbers.roundtripS8(Byte.MIN_VALUE) == Byte.MIN_VALUE);
        expect(Numbers.roundtripS8(Byte.MAX_VALUE) == Byte.MAX_VALUE);

        expect(Numbers.roundtripU16((short) 1) == (short) 1);
        expect(Numbers.roundtripU16((short) 0) == (short) 0);
        expect(Numbers.roundtripU16((short) 0xffff) == (short) 0xffff);

        expect(Numbers.roundtripS16((short) 1) == (short) 1);
        expect(Numbers.roundtripS16(Short.MIN_VALUE) == Short.MIN_VALUE);
        expect(Numbers.roundtripS16(Short.MAX_VALUE) == Short.MAX_VALUE);

        expect(Numbers.roundtripU32(1) == 1);
        expect(Numbers.roundtripU32(0) == 0);
        expect(Numbers.roundtripU32(0xffffffff) == 0xffffffff);

        expect(Numbers.roundtripS32(1) == 1);
        expect(Numbers.roundtripS32(Integer.MIN_VALUE) == Integer.MIN_VALUE);
        expect(Numbers.roundtripS32(Integer.MAX_VALUE) == Integer.MAX_VALUE);

        expect(Numbers.roundtripU64(1L) == 1L);
        expect(Numbers.roundtripU64(0L) == 0L);
        expect(Numbers.roundtripU64(0xffffffffffffffffL) == 0xffffffffffffffffL);

        expect(Numbers.roundtripS64(1L) == 1L);
        expect(Numbers.roundtripS64(Long.MIN_VALUE) == Long.MIN_VALUE);
        expect(Numbers.roundtripS64(Long.MAX_VALUE) == Long.MAX_VALUE);

        expect(Numbers.roundtripF32(1.0F) == 1.0F);
        expect(Numbers.roundtripF32(Float.POSITIVE_INFINITY) == Float.POSITIVE_INFINITY);
        expect(Numbers.roundtripF32(Float.NEGATIVE_INFINITY) == Float.NEGATIVE_INFINITY);
        expect(Float.isNaN(Numbers.roundtripF32(Float.NaN)));

        expect(Numbers.roundtripF64(1.0D) == 1.0D);
        expect(Numbers.roundtripF64(Double.POSITIVE_INFINITY) == Double.POSITIVE_INFINITY);
        expect(Numbers.roundtripF64(Double.NEGATIVE_INFINITY) == Double.NEGATIVE_INFINITY);
        expect(Double.isNaN(Numbers.roundtripF64(Double.NaN)));

        expect(Numbers.roundtripChar((int) 'a') == (int) 'a');
        expect(Numbers.roundtripChar((int) ' ') == (int) ' ');
        expect(Numbers.roundtripChar("🚩".codePointAt(0)) == "🚩".codePointAt(0));

        Numbers.setScalar(2);
        expect(Numbers.getScalar() == 2);
        Numbers.setScalar(4);
        expect(Numbers.getScalar() == 4);
    }

    private static void expect(boolean v) {
        if (!v) {
            throw new AssertionError();
        }
    }
}
