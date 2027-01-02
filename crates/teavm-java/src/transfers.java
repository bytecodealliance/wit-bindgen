
                public static abstract class FutureVtable<T> {
                    protected abstract long newHandles();
                    protected abstract int startRead(int handle, int ptr);
                    protected abstract int startWrite(int handle, int ptr);
                    protected abstract int cancelRead(int handle);
                    protected abstract int cancelWrite(int handle);
                    protected abstract void dropReadable(int handle);
                    protected abstract void dropWritable(int handle);
                    protected abstract int size();
                    protected abstract int align();
                    protected abstract ArrayList<Cleanup> lower(T value, int ptr);
                    protected abstract T lift(int ptr);
                    protected abstract void dropUnsent(int ptr);

                    // Creates a connected writer/reader pair.
                    public final FuturePair<T> create() {
                        long handles = newHandles();
                        return new FuturePair<>(
                            new FutureWriter<>(this, (int) (handles >>> 32)),
                            new FutureReader<>(this, (int) handles));
                    }
                }

                public record FuturePair<T>(FutureWriter<T> writer, FutureReader<T> reader) {}

                public static final class FutureReader<T> implements AutoCloseable {
                    private final FutureVtable<T> vtable;
                    private int handle;

                    private FutureReader(FutureVtable<T> vtable, int handle) {
                        this.vtable = vtable;
                        this.handle = handle;
                    }

                    public static <T> FutureReader<T> fromHandle(FutureVtable<T> vtable, int handle) {
                        return new FutureReader<>(vtable, handle);
                    }

                    public int takeHandle() {
                        int result = handle;
                        handle = 0;
                        return result;
                    }

                    // Blocks until the value arrives; empty if the writer was dropped first.
                    public java.util.Optional<T> read() {
                        return startRead().await();
                    }

                    public ReadOperation startRead() {
                        Address buffer = Memory.malloc(Math.max(vtable.size(), 1), vtable.align());
                        return new ReadOperation(buffer, vtable.startRead(handle, buffer.toInt()));
                    }

                    @Override
                    public void close() {
                        if (handle != 0) {
                            vtable.dropReadable(handle);
                            handle = 0;
                        }
                    }

                    public final class ReadOperation implements Async.Waitable {
                        private final Address buffer;
                        private int packed;
                        private final int opHandle;
                        private boolean finished;

                        private ReadOperation(Address buffer, int packed) {
                            this.buffer = buffer;
                            this.packed = packed;
                            this.opHandle = handle;
                        }

                        public java.util.Optional<T> await() {
                            return finish(awaitStatus());
                        }

                        // Cancels the read; the value is still returned if it had already arrived.
                        public java.util.Optional<T> cancel() {
                            return finish(vtable.cancelRead(handle));
                        }

                        @Override
                        public int waitableHandle() {
                            return opHandle;
                        }

                        @Override
                        public int waitableEvent() {
                            return Async.EVENT_FUTURE_READ;
                        }

                        @Override
                        public boolean isDone() {
                            return packed != -1;
                        }

                        @Override
                        public boolean complete(int payload) {
                            packed = payload;
                            return true;
                        }

                        private int awaitStatus() {
                            if (!isDone()) {
                                Async.awaitOne(this);
                            }
                            return packed;
                        }

                        private java.util.Optional<T> finish(int status) {
                            if (finished) {
                                throw new IllegalStateException("operation already finished");
                            }
                            finished = true;
                            int code = status & 0xf;
                            T value = code == 0 ? vtable.lift(buffer.toInt()) : null;
                            Memory.free(buffer, Math.max(vtable.size(), 1), vtable.align());
                            if (code == 0) {
                                close();
                            }
                            return java.util.Optional.ofNullable(value);
                        }
                    }
                }

                public static final class FutureWriter<T> implements AutoCloseable {
                    private final FutureVtable<T> vtable;
                    private int handle;

                    private FutureWriter(FutureVtable<T> vtable, int handle) {
                        this.vtable = vtable;
                        this.handle = handle;
                    }

                    public static <T> FutureWriter<T> fromHandle(FutureVtable<T> vtable, int handle) {
                        return new FutureWriter<>(vtable, handle);
                    }

                    // Blocks until the value is read; false if the reader was dropped first.
                    public boolean write(T value) {
                        return startWrite(value).await();
                    }

                    public WriteOperation startWrite(T value) {
                        Address buffer = Memory.malloc(Math.max(vtable.size(), 1), vtable.align());
                        ArrayList<Cleanup> cleanup = vtable.lower(value, buffer.toInt());
                        return new WriteOperation(buffer, cleanup, vtable.startWrite(handle, buffer.toInt()));
                    }

                    @Override
                    public void close() {
                        if (handle != 0) {
                            vtable.dropWritable(handle);
                            handle = 0;
                        }
                    }

                    public final class WriteOperation implements Async.Waitable {
                        private final Address buffer;
                        private final ArrayList<Cleanup> cleanup;
                        private int packed;
                        private final int opHandle;
                        private boolean finished;

                        private WriteOperation(Address buffer, ArrayList<Cleanup> cleanup, int packed) {
                            this.buffer = buffer;
                            this.cleanup = cleanup;
                            this.packed = packed;
                            this.opHandle = handle;
                        }

                        public boolean await() {
                            return finish(awaitStatus());
                        }

                        // Cancels the write; returns true if it had already been delivered.
                        public boolean cancel() {
                            return finish(vtable.cancelWrite(handle));
                        }

                        @Override
                        public int waitableHandle() {
                            return opHandle;
                        }

                        @Override
                        public int waitableEvent() {
                            return Async.EVENT_FUTURE_WRITE;
                        }

                        @Override
                        public boolean isDone() {
                            return packed != -1;
                        }

                        @Override
                        public boolean complete(int payload) {
                            packed = payload;
                            return true;
                        }

                        private int awaitStatus() {
                            if (!isDone()) {
                                Async.awaitOne(this);
                            }
                            return packed;
                        }

                        private boolean finish(int status) {
                            if (finished) {
                                throw new IllegalStateException("operation already finished");
                            }
                            finished = true;
                            int code = status & 0xf;
                            if (code != 0) {
                                vtable.dropUnsent(buffer.toInt());
                            }
                            for (Cleanup c : cleanup) {
                                Memory.free(Address.fromInt(c.address), c.size, c.align);
                            }
                            Memory.free(buffer, Math.max(vtable.size(), 1), vtable.align());
                            if (code == 0) {
                                close();
                            }
                            return code == 0;
                        }
                    }
                }

                public static abstract class StreamVtable<T> {
                    protected abstract long newHandles();
                    protected abstract int startRead(int handle, int ptr, int count);
                    protected abstract int startWrite(int handle, int ptr, int count);
                    protected abstract int cancelRead(int handle);
                    protected abstract int cancelWrite(int handle);
                    protected abstract void dropReadable(int handle);
                    protected abstract void dropWritable(int handle);
                    protected abstract int size();
                    protected abstract int align();
                    protected abstract ArrayList<Cleanup> lower(T value, int ptr);
                    protected abstract T lift(int ptr);
                    protected abstract void dropUnsent(int ptr);

                    // Creates a connected writer/reader pair.
                    public final StreamPair<T> create() {
                        long handles = newHandles();
                        return new StreamPair<>(
                            new StreamWriter<>(this, (int) (handles >>> 32)),
                            new StreamReader<>(this, (int) handles));
                    }
                }

                public record StreamPair<T>(StreamWriter<T> writer, StreamReader<T> reader) {}

                public static final class StreamReader<T> implements AutoCloseable {
                    private final StreamVtable<T> vtable;
                    private int handle;

                    private StreamReader(StreamVtable<T> vtable, int handle) {
                        this.vtable = vtable;
                        this.handle = handle;
                    }

                    public static <T> StreamReader<T> fromHandle(StreamVtable<T> vtable, int handle) {
                        return new StreamReader<>(vtable, handle);
                    }

                    public int takeHandle() {
                        int result = handle;
                        handle = 0;
                        return result;
                    }

                    // Blocks until at least one item (up to `max`) arrives; empty once the writer is dropped.
                    public java.util.Optional<java.util.List<T>> read(int max) {
                        return startRead(max).await();
                    }

                    public ReadOperation startRead(int max) {
                        int size = Math.max(vtable.size() * max, 1);
                        Address buffer = Memory.malloc(size, vtable.align());
                        return new ReadOperation(buffer, size, vtable.startRead(handle, buffer.toInt(), max));
                    }

                    @Override
                    public void close() {
                        if (handle != 0) {
                            vtable.dropReadable(handle);
                            handle = 0;
                        }
                    }

                    public final class ReadOperation implements Async.Waitable {
                        private final Address buffer;
                        private final int size;
                        private int packed;
                        private final int opHandle;
                        private boolean finished;

                        private ReadOperation(Address buffer, int size, int packed) {
                            this.buffer = buffer;
                            this.size = size;
                            this.packed = packed;
                            this.opHandle = handle;
                        }

                        public java.util.Optional<java.util.List<T>> await() {
                            return finish(awaitStatus());
                        }

                        // Cancels the read; items that had already arrived are still returned.
                        public java.util.Optional<java.util.List<T>> cancel() {
                            return finish(vtable.cancelRead(handle));
                        }

                        @Override
                        public int waitableHandle() {
                            return opHandle;
                        }

                        @Override
                        public int waitableEvent() {
                            return Async.EVENT_STREAM_READ;
                        }

                        @Override
                        public boolean isDone() {
                            return packed != -1;
                        }

                        @Override
                        public boolean complete(int payload) {
                            packed = payload;
                            return true;
                        }

                        private int awaitStatus() {
                            if (!isDone()) {
                                Async.awaitOne(this);
                            }
                            return packed;
                        }

                        private java.util.Optional<java.util.List<T>> finish(int status) {
                            if (finished) {
                                throw new IllegalStateException("operation already finished");
                            }
                            finished = true;
                            int code = status & 0xf;
                            int count = status >>> 4;
                            ArrayList<T> items = new ArrayList<>(count);
                            for (int i = 0; i < count; i++) {
                                items.add(vtable.lift(buffer.toInt() + i * vtable.size()));
                            }
                            Memory.free(buffer, size, vtable.align());
                            if (code == 1 && count == 0) {
                                return java.util.Optional.empty();
                            }
                            return java.util.Optional.of(items);
                        }
                    }
                }

                public static final class StreamWriter<T> implements AutoCloseable {
                    private final StreamVtable<T> vtable;
                    private int handle;

                    private StreamWriter(StreamVtable<T> vtable, int handle) {
                        this.vtable = vtable;
                        this.handle = handle;
                    }

                    public static <T> StreamWriter<T> fromHandle(StreamVtable<T> vtable, int handle) {
                        return new StreamWriter<>(vtable, handle);
                    }

                    // Blocks until the reader accepts some of the items; returns how many were taken.
                    public int write(java.util.List<T> items) {
                        return startWrite(items).await();
                    }

                    public WriteOperation startWrite(java.util.List<T> items) {
                        int size = Math.max(vtable.size() * items.size(), 1);
                        Address buffer = Memory.malloc(size, vtable.align());
                        ArrayList<Cleanup> cleanup = new ArrayList<>();
                        for (int i = 0; i < items.size(); i++) {
                            cleanup.addAll(vtable.lower(items.get(i), buffer.toInt() + i * vtable.size()));
                        }
                        return new WriteOperation(buffer, size, cleanup,
                            vtable.startWrite(handle, buffer.toInt(), items.size()));
                    }

                    @Override
                    public void close() {
                        if (handle != 0) {
                            vtable.dropWritable(handle);
                            handle = 0;
                        }
                    }

                    public final class WriteOperation implements Async.Waitable {
                        private final Address buffer;
                        private final int size;
                        private final ArrayList<Cleanup> cleanup;
                        private int packed;
                        private final int opHandle;
                        private boolean finished;

                        private WriteOperation(Address buffer, int size, ArrayList<Cleanup> cleanup, int packed) {
                            this.buffer = buffer;
                            this.size = size;
                            this.cleanup = cleanup;
                            this.packed = packed;
                            this.opHandle = handle;
                        }

                        public int await() {
                            return finish(awaitStatus());
                        }

                        // Cancels the write; returns how many items had already been taken.
                        public int cancel() {
                            return finish(vtable.cancelWrite(handle));
                        }

                        @Override
                        public int waitableHandle() {
                            return opHandle;
                        }

                        @Override
                        public int waitableEvent() {
                            return Async.EVENT_STREAM_WRITE;
                        }

                        @Override
                        public boolean isDone() {
                            return packed != -1;
                        }

                        @Override
                        public boolean complete(int payload) {
                            packed = payload;
                            return true;
                        }

                        private int awaitStatus() {
                            if (!isDone()) {
                                Async.awaitOne(this);
                            }
                            return packed;
                        }

                        private int finish(int status) {
                            if (finished) {
                                throw new IllegalStateException("operation already finished");
                            }
                            finished = true;
                            int written = status >>> 4;
                            if (vtable.size() > 0) {
                                for (int i = written; i < size / vtable.size(); i++) {
                                    vtable.dropUnsent(buffer.toInt() + i * vtable.size());
                                }
                            }
                            for (Cleanup c : cleanup) {
                                Memory.free(Address.fromInt(c.address), c.size, c.align);
                            }
                            Memory.free(buffer, size, vtable.align());
                            return written;
                        }
                    }
                }
