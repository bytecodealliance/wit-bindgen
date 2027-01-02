package wit.worlds;

import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import wit.imports.test.lists.ToTest;
import wit.worlds.Runner.Tuple2;
import wit.worlds.Runner.Tuple3;

public class RunnerImpl {
    public static void run() {
        ToTest.emptyListParam(new byte[0]);
        ToTest.emptyStringParam("");
        expect(ToTest.emptyListResult().length == 0);
        expect(ToTest.emptyStringResult().isEmpty());

        ToTest.listParam(new byte[] { 1, 2, 3, 4 });
        ToTest.listParam2("foo");
        {
            ArrayList<String> list = new ArrayList<>();
            list.add("foo");
            list.add("bar");
            list.add("baz");
            ToTest.listParam3(list);
        }
        {
            ArrayList<ArrayList<String>> list = new ArrayList<>();
            ArrayList<String> a = new ArrayList<>();
            a.add("foo");
            a.add("bar");
            ArrayList<String> b = new ArrayList<>();
            b.add("baz");
            list.add(a);
            list.add(b);
            ToTest.listParam4(list);
        }
        {
            ArrayList<Tuple3<Byte, Integer, Byte>> list = new ArrayList<>();
            list.add(new Tuple3<>((byte) 1, 2, (byte) 3));
            list.add(new Tuple3<>((byte) 4, 5, (byte) 6));
            ToTest.listParam5(list);
        }
        {
            ArrayList<String> list = new ArrayList<>();
            for (int i = 0; i < 1000; i++) {
                list.add("string");
            }
            ToTest.listParamLarge(list);
        }
        expect(Arrays.equals(ToTest.listResult(), new byte[] { 1, 2, 3, 4, 5 }));
        expect(ToTest.listResult2().equals("hello!"));
        {
            ArrayList<String> res = ToTest.listResult3();
            expect(res.size() == 2);
            expect(res.get(0).equals("hello,"));
            expect(res.get(1).equals("world!"));
        }

        expect(ToTest.listRoundtrip(new byte[0]).length == 0);
        expect(Arrays.equals(ToTest.listRoundtrip("x".getBytes(StandardCharsets.UTF_8)), "x".getBytes(StandardCharsets.UTF_8)));
        expect(Arrays.equals(ToTest.listRoundtrip("hello".getBytes(StandardCharsets.UTF_8)), "hello".getBytes(StandardCharsets.UTF_8)));

        expect(ToTest.stringRoundtrip("x").equals("x"));
        expect(ToTest.stringRoundtrip("").equals(""));
        expect(ToTest.stringRoundtrip("hello").equals("hello"));
        expect(ToTest.stringRoundtrip("hello ⚑ world").equals("hello ⚑ world"));

        {
            byte[] u = new byte[] { 0, (byte) 0xff };
            byte[] s = new byte[] { Byte.MIN_VALUE, Byte.MAX_VALUE };
            Tuple2<byte[], byte[]> res = ToTest.listMinmax8(u, s);
            expect(Arrays.equals(res.f0, u));
            expect(Arrays.equals(res.f1, s));
        }
        {
            short[] u = new short[] { 0, (short) 0xffff };
            short[] s = new short[] { Short.MIN_VALUE, Short.MAX_VALUE };
            Tuple2<short[], short[]> res = ToTest.listMinmax16(u, s);
            expect(Arrays.equals(res.f0, u));
            expect(Arrays.equals(res.f1, s));
        }
        {
            int[] u = new int[] { 0, 0xffffffff };
            int[] s = new int[] { Integer.MIN_VALUE, Integer.MAX_VALUE };
            Tuple2<int[], int[]> res = ToTest.listMinmax32(u, s);
            expect(Arrays.equals(res.f0, u));
            expect(Arrays.equals(res.f1, s));
        }
        {
            long[] u = new long[] { 0L, 0xffffffffffffffffL };
            long[] s = new long[] { Long.MIN_VALUE, Long.MAX_VALUE };
            Tuple2<long[], long[]> res = ToTest.listMinmax64(u, s);
            expect(Arrays.equals(res.f0, u));
            expect(Arrays.equals(res.f1, s));
        }
        {
            float[] f = new float[] { -Float.MAX_VALUE, Float.MAX_VALUE, Float.NEGATIVE_INFINITY, Float.POSITIVE_INFINITY };
            double[] d = new double[] { -Double.MAX_VALUE, Double.MAX_VALUE, Double.NEGATIVE_INFINITY, Double.POSITIVE_INFINITY };
            Tuple2<float[], double[]> res = ToTest.listMinmaxFloat(f, d);
            expect(Arrays.equals(res.f0, f));
            expect(Arrays.equals(res.f1, d));
        }
        {
            ArrayList<Tuple2<String, byte[]>> headers = new ArrayList<>();
            headers.add(new Tuple2<>("Content-Type", "text/plain".getBytes(StandardCharsets.UTF_8)));
            headers.add(new Tuple2<>("Content-Length", "9".getBytes(StandardCharsets.UTF_8)));
            ArrayList<Tuple2<String, byte[]>> res = ToTest.wasiHttpHeadersRoundtrip(headers);
            expect(res.size() == 2);
            expect(res.get(0).f0.equals("Content-Type"));
            expect(Arrays.equals(res.get(0).f1, "text/plain".getBytes(StandardCharsets.UTF_8)));
            expect(res.get(1).f0.equals("Content-Length"));
            expect(Arrays.equals(res.get(1).f1, "9".getBytes(StandardCharsets.UTF_8)));
        }
    }

    private static void expect(boolean v) {
        if (!v) {
            throw new AssertionError();
        }
    }
}
