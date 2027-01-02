package wit.worlds;

import wit.imports.test.strings.ToTest;

public class RunnerImpl {
    public static void run() {
        ToTest.takeBasic("latin utf16");
        expect(ToTest.returnUnicode().equals("🚀🚀🚀 𠈄𓀀"));
        expect(ToTest.returnEmpty().equals(""));
        expect(ToTest.roundtrip("🚀🚀🚀 𠈄𓀀").equals("🚀🚀🚀 𠈄𓀀"));
    }

    private static void expect(boolean v) {
        if (!v) {
            throw new AssertionError();
        }
    }
}
