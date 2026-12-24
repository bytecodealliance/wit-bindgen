package wit.exports.test.strings;

public class ToTestImpl {
    public static void takeBasic(String s) {
        if (!s.equals("latin utf16")) {
            throw new AssertionError();
        }
    }

    public static String returnUnicode() {
        return "🚀🚀🚀 𠈄𓀀";
    }

    public static String returnEmpty() {
        return "";
    }

    public static String roundtrip(String s) {
        return s;
    }
}
