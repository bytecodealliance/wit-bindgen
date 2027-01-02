//@ wasmtime-flags = ['-Wcomponent-model-async', '-Wcomponent-model-async-stackful']
package wit.worlds;

import java.util.List;
import wit.imports.my.test.I;

public class RunnerImpl {
    private static void check(boolean ok) {
        if (!ok) throw new AssertionError();
    }

    public static void run() {
        var unit = new Runner.Tuple0();

        // Two imports pending at once, completed by two writes, all awaited together.
        var first = Runner.FutureOfTuple0.INSTANCE.create();
        var second = Runner.FutureOfTuple0.INSTANCE.create();
        var call1 = I.pendingImportAsync(first.reader());
        var call2 = I.pendingImportAsync(second.reader());
        check(!call1.isDone() && !call2.isDone());

        var write1 = first.writer().startWrite(unit);
        var write2 = second.writer().startWrite(unit);
        Runner.Async.waitAll(List.of(call1, call2, write1, write2));
        check(call1.isDone() && call2.isDone());
        call1.await();
        call2.await();
        check(write1.await());
        check(write2.await());

        // waitAny returns whichever call finishes first.
        var third = Runner.FutureOfTuple0.INSTANCE.create();
        var fourth = Runner.FutureOfTuple0.INSTANCE.create();
        var call3 = I.pendingImportAsync(third.reader());
        var call4 = I.pendingImportAsync(fourth.reader());
        var write4 = fourth.writer().startWrite(unit);
        var done = Runner.Async.waitAny(List.of(call3, call4));
        check(done == call4);
        call4.await();
        check(write4.await());
        var write3 = third.writer().startWrite(unit);
        call3.await();
        check(write3.await());

        // Cancelling a call that is still waiting stops it without a result.
        var fifth = Runner.FutureOfTuple0.INSTANCE.create();
        var call5 = I.pendingImportAsync(fifth.reader());
        check(!call5.isDone());
        check(call5.cancel().isEmpty());
        check(!fifth.writer().write(unit));
    }
}
