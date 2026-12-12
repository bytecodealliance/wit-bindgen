//@ wasmtime-flags = '-Wcomponent-model-accessors'
package wit.exports.test.accessors;

import wit.exports.test.accessors.I.Blob;
import wit.worlds.Test.Result;
import wit.worlds.Test.Tuple0;

public class IImpl {
    private static int counter = 0;
    private static int bounded = 0;
    private static long maxSize = 1024;

    private static final class MyBlob extends Blob {
        final byte[] contents;
        long position = 0;
        String label = "";

        MyBlob(byte[] contents) {
            this.contents = contents;
        }

        @Override
        public byte[] contents() {
            return contents.clone();
        }

        @Override
        public long getPosition() {
            return position;
        }

        @Override
        public void setPosition(long value) {
            position = value;
        }

        @Override
        public String getLabel() {
            return label;
        }

        @Override
        public Result<Tuple0, String> setLabel(String value) {
            if (value.isEmpty()) return Result.err("label must not be empty");
            label = value;
            return Result.ok(new Tuple0());
        }
    }

    public static int getCounter() {
        return counter;
    }

    public static void setCounter(int value) {
        counter = value;
    }

    public static String getReadOnly() {
        return "read only";
    }

    public static int getBounded() {
        return bounded;
    }

    public static Result<Tuple0, String> setBounded(int value) {
        if (Integer.compareUnsigned(value, 100) > 0) {
            return Result.err(Integer.toUnsignedString(value) + " is out of bounds");
        }
        bounded = value;
        return Result.ok(new Tuple0());
    }

    public static Blob blobConstructor(byte[] init) {
        return new MyBlob(init);
    }

    public static long blobGetMaxSize() {
        return maxSize;
    }

    public static Result<Tuple0, String> blobSetMaxSize(long value) {
        if (value == 0) return Result.err("max size must be nonzero");
        maxSize = value;
        return Result.ok(new Tuple0());
    }
}
