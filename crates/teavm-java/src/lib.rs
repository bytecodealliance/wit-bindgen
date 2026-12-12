use anyhow::Result;
use heck::{ToLowerCamelCase, ToShoutySnakeCase, ToUpperCamelCase};

pub mod wasm_shim;
use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
    iter, mem,
    ops::Deref,
};
use wit_bindgen_core::{
    Direction, Files, InterfaceGenerator as _, Ns, Source, WorldGenerator,
    abi::{self, AbiVariant, Bindgen, Bitcast, Instruction, LiftLower, WasmType},
    uwrite, uwriteln,
    wit_parser::{
        Alignment, ArchitectureSize, Docs, Enum, Flags, FlagsRepr, Function, FunctionKind, Handle,
        Int, InterfaceId, Record, Resolve, Result_, SizeAlign, Tuple, Type, TypeDef, TypeDefKind,
        TypeId, TypeOwner, Variant, WorldId, WorldKey,
    },
};

const IMPORTS: &str = "\
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.Map;

import org.teavm.interop.Address;
import org.teavm.interop.Import;
import org.teavm.interop.Export;
import org.teavm.runtime.heap.Heap;\
";

#[derive(Default, Debug, Clone)]
#[cfg_attr(feature = "clap", derive(clap::Args))]
pub struct Opts {
    /// Whether or not to generate a stub class for exported functions
    #[cfg_attr(feature = "clap", arg(long))]
    pub generate_stub: bool,
}

impl Opts {
    pub fn build(&self) -> Box<dyn WorldGenerator> {
        Box::new(TeaVmJava {
            opts: self.clone(),
            ..TeaVmJava::default()
        })
    }
}

struct InterfaceFragment {
    src: String,
    stub: String,
}

#[derive(Default)]
pub struct TeaVmJava {
    opts: Opts,
    name: String,
    world: Option<WorldId>,
    return_area_size: ArchitectureSize,
    return_area_align: Alignment,
    tuple_counts: HashSet<usize>,
    needs_cleanup: bool,
    needs_async: bool,
    needs_resources: bool,
    needs_transfers: bool,
    needs_error_context: bool,
    payload_vtables: HashMap<String, String>,
    payload_vtable_src: String,
    resources: HashMap<TypeId, Direction>,
    needs_result: bool,
    interface_fragments: HashMap<String, Vec<InterfaceFragment>>,
    world_fragments: Vec<InterfaceFragment>,
    sizes: SizeAlign,
    interface_names: HashMap<InterfaceId, String>,
}

impl TeaVmJava {
    fn qualifier(&self) -> String {
        format!("{}.", self.name)
    }

    fn interface<'a>(
        &'a mut self,
        resolve: &'a Resolve,
        world: WorldId,
        name: &'a str,
        direction: Direction,
        wit_module: &str,
    ) -> InterfaceGenerator<'a> {
        InterfaceGenerator {
            src: String::new(),
            stub: String::new(),
            r#gen: self,
            resolve,
            world,
            name,
            direction,
            wit_module: wit_module.to_owned(),
            resource_defs: Vec::new(),
            qualify_all: false,
        }
    }
}

impl WorldGenerator for TeaVmJava {
    fn preprocess(&mut self, resolve: &Resolve, world: WorldId) -> Result<()> {
        self.name = world_name(resolve, world);
        self.world = Some(world);
        self.sizes.fill(resolve, world)?;
        Ok(())
    }

    fn import_interface(
        &mut self,
        resolve: &Resolve,
        key: &WorldKey,
        id: InterfaceId,
        _files: &mut Files,
    ) -> Result<()> {
        let name = interface_name(resolve, key, Direction::Import);
        self.interface_names.insert(id, name.clone());
        let world = self.world.unwrap();
        let mut r#gen = self.interface(
            resolve,
            world,
            &name,
            Direction::Import,
            &resolve.name_world_key(key),
        );
        r#gen.types(id);

        for (_, func) in resolve.interfaces[id].functions.iter() {
            r#gen.import(&resolve.name_world_key(key), func);
        }

        r#gen.add_interface_fragment();

        Ok(())
    }

    fn import_funcs(
        &mut self,
        resolve: &Resolve,
        world: WorldId,
        funcs: &[(&str, &Function)],
        _files: &mut Files,
    ) -> Result<()> {
        let name = world_name(resolve, world);
        let mut r#gen = self.interface(resolve, world, &name, Direction::Import, "$root");

        for (_, func) in funcs {
            r#gen.import("$root", func);
        }

        r#gen.add_world_fragment();
        Ok(())
    }

    fn export_interface(
        &mut self,
        resolve: &Resolve,
        key: &WorldKey,
        id: InterfaceId,
        _files: &mut Files,
    ) -> Result<()> {
        let name = interface_name(resolve, key, Direction::Export);
        self.interface_names.insert(id, name.clone());
        let world = self.world.unwrap();
        let mut r#gen = self.interface(
            resolve,
            world,
            &name,
            Direction::Export,
            &resolve.name_world_key(key),
        );
        r#gen.types(id);

        for (_, func) in resolve.interfaces[id].functions.iter() {
            r#gen.export(Some(&resolve.name_world_key(key)), func);
        }

        r#gen.add_interface_fragment();
        Ok(())
    }

    fn export_funcs(
        &mut self,
        resolve: &Resolve,
        world: WorldId,
        funcs: &[(&str, &Function)],
        _files: &mut Files,
    ) -> Result<()> {
        let name = world_name(resolve, world);
        let mut r#gen = self.interface(resolve, world, &name, Direction::Export, "$root");

        for (_, func) in funcs {
            r#gen.export(None, func);
        }

        r#gen.add_world_fragment();
        Ok(())
    }

    fn import_types(
        &mut self,
        resolve: &Resolve,
        world: WorldId,
        types: &[(&str, TypeId)],
        _files: &mut Files,
    ) -> Result<()> {
        let name = world_name(resolve, world);
        let mut r#gen = self.interface(resolve, world, &name, Direction::Import, "$root");

        for (ty_name, ty) in types {
            r#gen.define_type(ty_name, *ty);
        }

        r#gen.add_world_fragment();
        Ok(())
    }

    fn finish(&mut self, resolve: &Resolve, id: WorldId, files: &mut Files) -> Result<()> {
        let name = world_name(resolve, id);
        let (package, name) = split_qualified_name(&name);

        let mut src = Source::default();
        let version = env!("CARGO_PKG_VERSION");
        wit_bindgen_core::generated_preamble(&mut src, version);

        uwrite!(
            src,
            "package {package};

             {IMPORTS}

             public final class {name} {{
                private {name}() {{}}

                @Export(name = \"cabi_realloc\")
                public static int cabiRealloc(int ptr, int oldSize, int align, int newSize) {{
                    if (newSize == 0) {{
                        if (oldSize != 0 && ptr > align) {{
                            Heap.release(Address.fromInt(ptr));
                        }}
                        return align;
                    }}
                    int alignedNewSize = (newSize + 7) & ~7;
                    if (oldSize == 0 || ptr <= align) {{
                        return Heap.alloc(alignedNewSize).toInt();
                    }}
                    return Heap.realloc(Address.fromInt(ptr), alignedNewSize).toInt();
                }}

                public static final class Memory {{
                    private Memory() {{}}

                    public static Address malloc(int size, int align) {{
                        if (size == 0) {{
                            return Address.fromInt(align);
                        }}
                        return Heap.alloc((size + 7) & ~7);
                    }}

                    public static void free(Address address, int size, int align) {{
                        if (size != 0 && address.toInt() > align) {{
                            Heap.release(address);
                        }}
                    }}

                    public static void getBytes(Address address, byte[] dst, int offset, int length) {{
                        for (int i = 0; i < length; ++i) {{
                            dst[offset + i] = address.add(i).getByte();
                        }}
                    }}

                    public static void putBytes(Address address, byte[] src, int offset, int length) {{
                        for (int i = 0; i < length; ++i) {{
                            address.add(i).putByte(src[offset + i]);
                        }}
                    }}

                    public static void getShorts(Address address, short[] dst, int offset, int length) {{
                        for (int i = 0; i < length; ++i) {{
                            dst[offset + i] = address.add(i * 2).getShort();
                        }}
                    }}

                    public static void putShorts(Address address, short[] src, int offset, int length) {{
                        for (int i = 0; i < length; ++i) {{
                            address.add(i * 2).putShort(src[offset + i]);
                        }}
                    }}

                    public static void getInts(Address address, int[] dst, int offset, int length) {{
                        for (int i = 0; i < length; ++i) {{
                            dst[offset + i] = address.add(i * 4).getInt();
                        }}
                    }}

                    public static void putInts(Address address, int[] src, int offset, int length) {{
                        for (int i = 0; i < length; ++i) {{
                            address.add(i * 4).putInt(src[offset + i]);
                        }}
                    }}

                    public static void getLongs(Address address, long[] dst, int offset, int length) {{
                        for (int i = 0; i < length; ++i) {{
                            dst[offset + i] = address.add(i * 8).getLong();
                        }}
                    }}

                    public static void putLongs(Address address, long[] src, int offset, int length) {{
                        for (int i = 0; i < length; ++i) {{
                            address.add(i * 8).putLong(src[offset + i]);
                        }}
                    }}

                    public static void getFloats(Address address, float[] dst, int offset, int length) {{
                        for (int i = 0; i < length; ++i) {{
                            dst[offset + i] = address.add(i * 4).getFloat();
                        }}
                    }}

                    public static void putFloats(Address address, float[] src, int offset, int length) {{
                        for (int i = 0; i < length; ++i) {{
                            address.add(i * 4).putFloat(src[offset + i]);
                        }}
                    }}

                    public static void getDoubles(Address address, double[] dst, int offset, int length) {{
                        for (int i = 0; i < length; ++i) {{
                            dst[offset + i] = address.add(i * 8).getDouble();
                        }}
                    }}

                    public static void putDoubles(Address address, double[] src, int offset, int length) {{
                        for (int i = 0; i < length; ++i) {{
                            address.add(i * 8).putDouble(src[offset + i]);
                        }}
                    }}
                }}
            "
        );

        src.push_str(
            &self
                .world_fragments
                .iter()
                .map(|f| f.src.deref())
                .collect::<Vec<_>>()
                .join("\n"),
        );

        for &count in &self.tuple_counts {
            let (type_params, instance) = if count == 0 {
                (
                    String::new(),
                    "public static final Tuple0 INSTANCE = new Tuple0();",
                )
            } else {
                (
                    format!(
                        "<{}>",
                        (0..count)
                            .map(|index| format!("T{index}"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    "",
                )
            };
            let value_params = (0..count)
                .map(|index| format!("T{index} f{index}"))
                .collect::<Vec<_>>()
                .join(", ");
            let fields = (0..count)
                .map(|index| format!("public final T{index} f{index};"))
                .collect::<Vec<_>>()
                .join("\n");
            let inits = (0..count)
                .map(|index| format!("this.f{index} = f{index};"))
                .collect::<Vec<_>>()
                .join("\n");

            uwrite!(
                src,
                "
                public static final class Tuple{count}{type_params} {{
                    {fields}

                    public Tuple{count}({value_params}) {{
                        {inits}
                    }}

                    {instance}
                }}
                "
            )
        }

        if self.needs_result {
            src.push_str(
                r#"
                public static final class Result<Ok, Err> {
                    public final byte tag;
                    private final Object value;

                    private Result(byte tag, Object value) {
                        this.tag = tag;
                        this.value = value;
                    }

                    public static <Ok, Err> Result<Ok, Err> ok(Ok ok) {
                        return new Result<>(OK, ok);
                    }

                    public static <Ok, Err> Result<Ok, Err> err(Err err) {
                        return new Result<>(ERR, err);
                    }

                    public Ok getOk() {
                        if (this.tag == OK) {
                            return (Ok) this.value;
                        } else {
                            throw new RuntimeException("expected OK, got " + this.tag);
                        }
                    }

                    public Err getErr() {
                        if (this.tag == ERR) {
                            return (Err) this.value;
                        } else {
                            throw new RuntimeException("expected ERR, got " + this.tag);
                        }
                    }

                    public static final byte OK = 0;
                    public static final byte ERR = 1;
                }
                "#,
            )
        }

        if self.needs_cleanup {
            src.push_str(
                "
                public static final class Cleanup {
                    public final int address;
                    public final int size;
                    public final int align;

                    public Cleanup(int address, int size, int align) {
                        this.address = address;
                        this.size = size;
                        this.align = align;
                    }
                }
                ",
            );
        }

        if self.needs_resources {
            src.push_str(
                r#"
                public static final class ResourceTable {
                    private ResourceTable() {}

                    private static final HashMap<Integer, Object> TABLE = new HashMap<>();
                    private static int next = 1;

                    public static int add(Object value) {
                        int rep = next++;
                        TABLE.put(rep, value);
                        return rep;
                    }

                    public static Object get(int rep) {
                        return TABLE.get(rep);
                    }

                    public static Object remove(int rep) {
                        return TABLE.remove(rep);
                    }
                }
                "#,
            );
        }

        if self.needs_async {
            src.push_str(
                r#"
                public static final class Async {
                    private Async() {}

                    @Import(name = "[waitable-set-new]", module = "$root")
                    private static native int waitableSetNew();

                    @Import(name = "[waitable-set-wait]", module = "$root")
                    private static native int waitableSetWait(int set, int event);

                    @Import(name = "[waitable-set-drop]", module = "$root")
                    private static native void waitableSetDrop(int set);

                    @Import(name = "[waitable-join]", module = "$root")
                    private static native void waitableJoin(int waitable, int set);

                    @Import(name = "[subtask-drop]", module = "$root")
                    private static native void subtaskDrop(int subtask);

                    @Import(name = "[subtask-cancel]", module = "$root")
                    private static native int subtaskCancel(int subtask);

                    @Import(name = "[thread-yield]", module = "$root")
                    private static native int threadYield();

                    // Blocks the current task until the host resumes it; returns false if the task was cancelled.
                    public static boolean yieldBlocking() {
                        return threadYield() == 0;
                    }

                    private static final int EVENT_SUBTASK = 1;
                    private static final int SUBTASK_RETURNED = 2;

                    // A pending operation that can be waited on, alone or together with others.
                    public interface Waitable {
                        int waitableHandle();
                        int waitableEvent();
                        boolean isDone();
                        // Records an event payload; returns true once the operation has finished.
                        boolean complete(int payload);
                    }

                    // Waits on several pending operations at once.
                    public static final class WaitableSet implements AutoCloseable {
                        private final int set = waitableSetNew();
                        private final ArrayList<Waitable> pending = new ArrayList<>();
                        private final ArrayList<Waitable> ready = new ArrayList<>();

                        public WaitableSet add(Waitable waitable) {
                            if (waitable.isDone()) {
                                ready.add(waitable);
                            } else {
                                waitableJoin(waitable.waitableHandle(), set);
                                pending.add(waitable);
                            }
                            return this;
                        }

                        // Blocks until one of the added operations finishes and returns it.
                        public Waitable next() {
                            if (!ready.isEmpty()) {
                                return ready.remove(0);
                            }
                            if (pending.isEmpty()) {
                                throw new IllegalStateException("no pending operations");
                            }
                            Address event = Memory.malloc(8, 4);
                            try {
                                while (true) {
                                    int code = waitableSetWait(set, event.toInt());
                                    int handle = event.getInt();
                                    int payload = event.add(4).getInt();
                                    for (Waitable waitable : pending) {
                                        if (waitable.waitableHandle() == handle && waitable.waitableEvent() == code) {
                                            if (waitable.complete(payload)) {
                                                waitableJoin(handle, 0);
                                                pending.remove(waitable);
                                                return waitable;
                                            }
                                            break;
                                        }
                                    }
                                }
                            } finally {
                                Memory.free(event, 8, 4);
                            }
                        }

                        @Override
                        public void close() {
                            for (Waitable waitable : pending) {
                                waitableJoin(waitable.waitableHandle(), 0);
                            }
                            pending.clear();
                            waitableSetDrop(set);
                        }
                    }

                    // Blocks until one of the operations finishes and returns it.
                    public static Waitable waitAny(java.util.List<? extends Waitable> waitables) {
                        try (WaitableSet set = new WaitableSet()) {
                            for (Waitable waitable : waitables) {
                                set.add(waitable);
                            }
                            return set.next();
                        }
                    }

                    // Blocks until every operation has finished.
                    public static void waitAll(java.util.List<? extends Waitable> waitables) {
                        try (WaitableSet set = new WaitableSet()) {
                            int count = 0;
                            for (Waitable waitable : waitables) {
                                set.add(waitable);
                                count++;
                            }
                            for (int i = 0; i < count; i++) {
                                set.next();
                            }
                        }
                    }

                    public static void awaitOne(Waitable waitable) {
                        try (WaitableSet set = new WaitableSet()) {
                            set.add(waitable).next();
                        }
                    }

                    public interface Finisher<T> {
                        T finish();
                    }

                    // An async import call that has been started but not yet awaited.
                    public static final class Subtask<T> implements Waitable {
                        private final int handle;
                        private int state;
                        private final Finisher<T> finisher;
                        private boolean finished;

                        public Subtask(int packed, Finisher<T> finisher) {
                            this.state = packed & 0xf;
                            this.handle = packed >>> 4;
                            this.finisher = finisher;
                        }

                        @Override
                        public int waitableHandle() {
                            return handle;
                        }

                        @Override
                        public int waitableEvent() {
                            return EVENT_SUBTASK;
                        }

                        @Override
                        public boolean isDone() {
                            return handle == 0 || state >= SUBTASK_RETURNED;
                        }

                        @Override
                        public boolean complete(int payload) {
                            state = payload & 0xf;
                            return state >= SUBTASK_RETURNED;
                        }

                        // Blocks until the call returns and yields its result.
                        // Requests cancellation and blocks until the call stops. Returns its result if
                        // it had already returned, or empty if it was cancelled first. Memory lent to a
                        // cancelled call is not reclaimed.
                        public java.util.Optional<T> cancel() {
                            if (finished) {
                                throw new IllegalStateException("subtask already awaited");
                            }
                            finished = true;
                            if (handle != 0 && state < SUBTASK_RETURNED) {
                                state = subtaskCancel(handle) & 0xf;
                            }
                            if (handle != 0) {
                                subtaskDrop(handle);
                            }
                            if (state == SUBTASK_RETURNED) {
                                return java.util.Optional.ofNullable(finisher.finish());
                            }
                            return java.util.Optional.empty();
                        }

                        public T await() {
                            if (finished) {
                                throw new IllegalStateException("subtask already awaited");
                            }
                            finished = true;
                            if (!isDone()) {
                                awaitOne(this);
                            }
                            if (handle != 0) {
                                subtaskDrop(handle);
                            }
                            return finisher.finish();
                        }
                    }

                    public static void awaitSubtask(int packed) {
                        new Subtask<Void>(packed, () -> null).await();
                    }

                    public static final int EVENT_STREAM_READ = 2;
                    public static final int EVENT_STREAM_WRITE = 3;
                    public static final int EVENT_FUTURE_READ = 4;
                    public static final int EVENT_FUTURE_WRITE = 5;
                }
                "#,
            );
        }

        if self.needs_error_context {
            src.push_str(
                r#"
                public static final class ErrorContext implements AutoCloseable {
                    @Import(name = "[error-context-new-utf8]", module = "$root")
                    private static native int errorContextNew(int ptr, int len);

                    @Import(name = "[error-context-debug-message-utf8]", module = "$root")
                    private static native void errorContextDebugMessage(int handle, int retptr);

                    @Import(name = "[error-context-drop]", module = "$root")
                    private static native void errorContextDrop(int handle);

                    private int handle;

                    private ErrorContext(int handle) {
                        this.handle = handle;
                    }

                    public static ErrorContext fromHandle(int handle) {
                        return new ErrorContext(handle);
                    }

                    public static ErrorContext create(String message) {
                        byte[] bytes = message.getBytes(StandardCharsets.UTF_8);
                        Address address = Memory.malloc(bytes.length, 1);
                        Memory.putBytes(address, bytes, 0, bytes.length);
                        int handle = errorContextNew(address.toInt(), bytes.length);
                        Memory.free(address, bytes.length, 1);
                        return new ErrorContext(handle);
                    }

                    public String debugMessage() {
                        Address ret = Memory.malloc(8, 4);
                        errorContextDebugMessage(handle, ret.toInt());
                        Address ptr = Address.fromInt(ret.getInt());
                        int len = ret.add(4).getInt();
                        byte[] bytes = new byte[len];
                        Memory.getBytes(ptr, bytes, 0, len);
                        Memory.free(ptr, len, 1);
                        Memory.free(ret, 8, 4);
                        return new String(bytes, StandardCharsets.UTF_8);
                    }

                    public int takeHandle() {
                        int result = handle;
                        handle = 0;
                        return result;
                    }

                    @Override
                    public void close() {
                        if (handle != 0) {
                            errorContextDrop(handle);
                            handle = 0;
                        }
                    }
                }
                "#,
            );
        }

        if self.needs_transfers {
            src.push_str(include_str!("transfers.java"));
            src.push_str(&self.payload_vtable_src);
        }

        if !self.return_area_size.is_empty() {
            let size = self.return_area_size.size_wasm32();
            let align = self.return_area_align.align_wasm32();

            uwriteln!(
                src,
                "public static final int RETURN_AREA = Memory.malloc({size}, {align}).toInt();",
            );
        }

        src.push_str("}\n");

        let directory = package.replace('.', "/");
        files.push(&format!("{directory}/{name}.java"), indent(&src).as_bytes());

        let generate_stub =
            |package: &str, name, fragments: &[InterfaceFragment], files: &mut Files| {
                let b = fragments
                    .iter()
                    .map(|f| f.stub.deref())
                    .collect::<Vec<_>>()
                    .join("\n");

                let mut body = Source::default();
                wit_bindgen_core::generated_preamble(&mut body, version);
                uwriteln!(
                    &mut body,
                    "package {package};

                 {IMPORTS}

                 public class {name} {{
                     {b}
                 }}
                "
                );

                let directory = package.replace('.', "/");
                files.push(
                    &format!("{directory}/{name}.java"),
                    indent(&body).as_bytes(),
                );
            };

        if self.opts.generate_stub {
            generate_stub(
                &package,
                format!("{name}Impl"),
                &self.world_fragments,
                files,
            );
        }

        for (name, fragments) in &self.interface_fragments {
            let (package, name) = split_qualified_name(name);

            let b = fragments
                .iter()
                .map(|f| f.src.deref())
                .collect::<Vec<_>>()
                .join("\n");

            let mut body = Source::default();
            wit_bindgen_core::generated_preamble(&mut body, version);
            uwriteln!(
                &mut body,
                "package {package};

                 {IMPORTS}

                 public final class {name} {{
                     private {name}() {{}}

                     {b}
                 }}
                "
            );

            let directory = package.replace('.', "/");
            files.push(
                &format!("{directory}/{name}.java"),
                indent(&body).as_bytes(),
            );

            if self.opts.generate_stub {
                generate_stub(&package, format!("{name}Impl"), fragments, files);
            }
        }

        Ok(())
    }
}

struct InterfaceGenerator<'a> {
    src: String,
    stub: String,
    r#gen: &'a mut TeaVmJava,
    resolve: &'a Resolve,
    world: WorldId,
    name: &'a str,
    direction: Direction,
    wit_module: String,
    resource_defs: Vec<ResourceDef>,
    // Generate fully qualified type names, for code emitted outside the interface class.
    qualify_all: bool,
}

struct ResourceDef {
    id: TypeId,
    name: String,
    body: String,
}

impl InterfaceGenerator<'_> {
    fn qualifier(&self, when: bool, ty: &TypeDef) -> String {
        if let TypeOwner::Interface(id) = &ty.owner {
            if let Some(name) = self.r#gen.interface_names.get(id) {
                if name != self.name {
                    return format!("{name}.");
                }
            }
        }

        if when || self.qualify_all {
            format!("{}.", self.name)
        } else {
            String::new()
        }
    }

    // Java forbids a nested class named like its enclosing class.
    fn type_ident(&self, owner: &str, name: &str) -> String {
        let ident = name.to_upper_camel_case();
        if owner.rsplit('.').next() == Some(ident.as_str()) {
            format!("{ident}_")
        } else {
            ident
        }
    }

    // Case classes are nested in the variant, which is nested in its owner,
    // and Java forbids reusing the name of any enclosing class.
    fn variant_case_class(&mut self, id: TypeId, case_name: &str) -> String {
        let ident = case_name.to_upper_camel_case();
        let variant = self.type_name_with_qualifier(&Type::Id(id), false);
        let variant = variant.rsplit('.').next().unwrap_or("").to_string();
        let enclosing = match &self.resolve.types[id].owner {
            TypeOwner::Interface(i) => self.r#gen.interface_names.get(i).cloned(),
            _ => None,
        };
        let enclosing = enclosing.unwrap_or_else(|| self.name.to_string());
        let enclosing = enclosing.rsplit('.').next().unwrap_or("");
        if ident == variant || ident == enclosing {
            format!("{ident}_")
        } else {
            ident
        }
    }

    // Futures and streams are used through a per-payload vtable, generated
    // once per distinct payload type from the first function mentioning it.
    fn generate_payloads(&mut self, func: &Function) {
        let module = match self.direction {
            Direction::Import => self.wit_module.clone(),
            Direction::Export => format!("[export]{}", self.wit_module),
        };

        for (index, ty) in func
            .find_futures_and_streams(self.resolve)
            .into_iter()
            .enumerate()
        {
            let (is_future, payload) = match &self.resolve.types[ty].kind {
                TypeDefKind::Future(payload) => (true, *payload),
                TypeDefKind::Stream(payload) => (false, *payload),
                _ => unreachable!(),
            };
            let key = self.payload_key(is_future, payload.as_ref());
            if self.r#gen.payload_vtables.contains_key(&key) {
                continue;
            }

            self.r#gen.needs_transfers = true;
            self.r#gen.needs_async = true;
            self.r#gen.needs_cleanup = true;

            let kind = if is_future { "future" } else { "stream" };
            let camel = if is_future { "Future" } else { "Stream" };
            let element = match payload.as_ref() {
                Some(ty) => self.type_name_boxed(ty, true),
                None => {
                    self.r#gen.tuple_counts.insert(0);
                    format!("{}Tuple0", self.r#gen.qualifier())
                }
            };

            let mut class = format!("{camel}Of{}", sanitize_type(&element));
            while self.r#gen.payload_vtables.values().any(|v| *v == class) {
                class.push('_');
            }

            self.qualify_all = true;
            let (size, align, lower, lift, drop_unsent) = if let Some(ty) = payload {
                let ty = &ty;
                let size = self.r#gen.sizes.size(ty).size_wasm32();
                let align = self.r#gen.sizes.align(ty).align_wasm32();

                let mut lower = FunctionBindgen::new(self, "", Box::new([]));
                abi::lower_to_memory(
                    lower.r#gen.resolve,
                    lower.r#gen.world,
                    &mut lower,
                    "ptr".to_string(),
                    "value".to_string(),
                    ty,
                );
                let mut registered = String::new();
                for Cleanup {
                    address,
                    size,
                    align,
                } in &lower.cleanup
                {
                    uwriteln!(
                        registered,
                        "cleanupList.add(new {}Cleanup({address}, {size}, {align}));",
                        lower.r#gen.r#gen.qualifier()
                    );
                }
                let lower = format!("{}{registered}", lower.src);

                let mut lift = FunctionBindgen::new(self, "", Box::new([]));
                let result = abi::lift_from_memory(
                    lift.r#gen.resolve,
                    lift.r#gen.world,
                    &mut lift,
                    "ptr".to_string(),
                    ty,
                );
                let lift_src = lift.src;
                let mut dealloc = FunctionBindgen::new(self, "", Box::new([]));
                abi::deallocate_lists_in_types(
                    dealloc.r#gen.resolve,
                    dealloc.r#gen.world,
                    std::slice::from_ref(ty),
                    &["ptr".to_string()],
                    true,
                    &mut dealloc,
                );
                let lift = format!(
                    "{lift_src}
                     {element} payloadValue = {result};
                     {}
                     return payloadValue;",
                    dealloc.src
                );
                let mut unsent = FunctionBindgen::new(self, "", Box::new([]));
                unsent.keep_memory = true;
                abi::deallocate_lists_and_own_in_types(
                    unsent.r#gen.resolve,
                    unsent.r#gen.world,
                    std::slice::from_ref(ty),
                    &["ptr".to_string()],
                    true,
                    &mut unsent,
                );
                (size, align, lower, lift, unsent.src.to_string())
            } else {
                (
                    0,
                    1,
                    String::new(),
                    format!("return {}Tuple0.INSTANCE;", self.r#gen.qualifier()),
                    String::new(),
                )
            };

            self.qualify_all = false;
            let q = self.r#gen.qualifier();
            let count_param = if is_future { "" } else { ", int count" };
            let count_arg = if is_future { "" } else { ", count" };
            let native = |name: &str, params: &str, ret: &str, prefix: &str| {
                format!(
                    "@Import(name = \"{prefix}[{kind}-{name}-{index}]{func}\", module = \"{module}\")
                     private static native {ret} wasm{}({params});",
                    name.to_upper_camel_case(),
                    func = func.name,
                )
            };
            let new = native("new", "", "long", "");
            let read = native(
                "read",
                &format!("int handle, int ptr{count_param}"),
                "int",
                "[async-lower]",
            );
            let write = native(
                "write",
                &format!("int handle, int ptr{count_param}"),
                "int",
                "[async-lower]",
            );
            let cancel_read = native("cancel-read", "int handle", "int", "");
            let cancel_write = native("cancel-write", "int handle", "int", "");
            let drop_readable = native("drop-readable", "int handle", "void", "");
            let drop_writable = native("drop-writable", "int handle", "void", "");

            uwrite!(
                self.r#gen.payload_vtable_src,
                "
                public static final class {class} extends {q}{camel}Vtable<{element}> {{
                    public static final {class} INSTANCE = new {class}();

                    private {class}() {{}}

                    {new}
                    {read}
                    {write}
                    {cancel_read}
                    {cancel_write}
                    {drop_readable}
                    {drop_writable}

                    @Override protected long newHandles() {{ return wasmNew(); }}
                    @Override protected int startRead(int handle, int ptr{count_param}) {{ return wasmRead(handle, ptr{count_arg}); }}
                    @Override protected int startWrite(int handle, int ptr{count_param}) {{ return wasmWrite(handle, ptr{count_arg}); }}
                    @Override protected int cancelRead(int handle) {{ return wasmCancelRead(handle); }}
                    @Override protected int cancelWrite(int handle) {{ return wasmCancelWrite(handle); }}
                    @Override protected void dropReadable(int handle) {{ wasmDropReadable(handle); }}
                    @Override protected void dropWritable(int handle) {{ wasmDropWritable(handle); }}
                    @Override protected int size() {{ return {size}; }}
                    @Override protected int align() {{ return {align}; }}

                    @Override protected ArrayList<{q}Cleanup> lower({element} value, int ptr) {{
                        ArrayList<{q}Cleanup> cleanupList = new ArrayList<>();
                        {lower}
                        return cleanupList;
                    }}

                    @Override protected {element} lift(int ptr) {{
                        {lift}
                    }}

                    // Drops the handles in a lowered value that was never transferred.
                    @Override protected void dropUnsent(int ptr) {{
                        {drop_unsent}
                    }}
                }}
                "
            );

            self.r#gen.payload_vtables.insert(key, class);
        }
    }

    fn payload_key(&mut self, is_future: bool, payload: Option<&Type>) -> String {
        let element = match payload {
            Some(ty) => self.type_name_boxed(ty, true),
            None => "unit".to_string(),
        };
        format!("{}:{element}", if is_future { "future" } else { "stream" })
    }

    // Name of the generated vtable class for a future/stream payload.
    fn payload_vtable(&mut self, is_future: bool, payload: Option<&Type>) -> String {
        let key = self.payload_key(is_future, payload);
        format!(
            "{}{}",
            self.r#gen.qualifier(),
            self.r#gen.payload_vtables[&key]
        )
    }

    fn resource_of(func: &Function) -> Option<TypeId> {
        func.kind.resource()
    }

    fn push_member(&mut self, func: &Function, code: &str) {
        match Self::resource_of(func) {
            Some(id) => self
                .resource_defs
                .iter_mut()
                .find(|def| def.id == id)
                .expect("resource defined before its functions")
                .body
                .push_str(code),
            None => self.src.push_str(code),
        }
    }

    fn is_method(func: &Function) -> bool {
        matches!(
            func.kind,
            FunctionKind::Method(_)
                | FunctionKind::AsyncMethod(_)
                | FunctionKind::MethodGetter(_)
                | FunctionKind::MethodSetter(_)
        )
    }

    fn flush_resources(&mut self) {
        let defs = mem::take(&mut self.resource_defs);
        for ResourceDef { id, name, body } in defs {
            let class = self.resource_class(id, &name, &body);
            self.src.push_str(&class);
        }
    }

    fn resource_class(&mut self, id: TypeId, name: &str, body: &str) -> String {
        let java_name = self.type_ident(self.name, name);
        let world = self.r#gen.qualifier();
        let module = self.wit_module.clone();
        match self.direction {
            Direction::Import => format!(
                r#"
                public static final class {java_name} implements AutoCloseable {{
                    private int handle;
                    private final boolean owned;

                    private {java_name}(int handle, boolean owned) {{
                        this.handle = handle;
                        this.owned = owned;
                    }}

                    public static {java_name} fromOwn(int handle) {{
                        return new {java_name}(handle, true);
                    }}

                    public static {java_name} fromBorrow(int handle) {{
                        return new {java_name}(handle, false);
                    }}

                    public int takeHandle() {{
                        int result = handle;
                        handle = 0;
                        return result;
                    }}

                    public int borrowHandle() {{
                        if (handle == 0) {{
                            throw new IllegalStateException("resource handle already consumed");
                        }}
                        return handle;
                    }}

                    @Import(name = "[resource-drop]{name}", module = "{module}")
                    private static native void wasmResourceDrop(int handle);

                    @Override
                    public void close() {{
                        if (owned && handle != 0) {{
                            int h = handle;
                            handle = 0;
                            wasmResourceDrop(h);
                        }}
                    }}

                    {body}
                }}
                "#
            ),
            Direction::Export => {
                let dtor = if module == "$root" {
                    format!("[dtor]{name}")
                } else {
                    format!("{module}#[dtor]{name}")
                };
                let _ = id;
                format!(
                    r#"
                    public static abstract class {java_name} {{
                        private int handle;
                        private int rep;

                        protected {java_name}() {{}}

                        public static {java_name} fromOwn(int handle) {{
                            {java_name} value = ({java_name}) {world}ResourceTable.get(wasmResourceRep(handle));
                            value.handle = handle;
                            return value;
                        }}

                        public static {java_name} fromBorrow(int rep) {{
                            return ({java_name}) {world}ResourceTable.get(rep);
                        }}

                        public final int takeHandle() {{
                            if (rep == 0) {{
                                rep = {world}ResourceTable.add(this);
                            }}
                            return wasmResourceNew(rep);
                        }}

                        // Borrows of a locally defined resource are passed as the rep.
                        public final int borrowHandle() {{
                            if (rep == 0) {{
                                rep = {world}ResourceTable.add(this);
                            }}
                            return rep;
                        }}

                        @Import(name = "[resource-new]{name}", module = "[export]{module}")
                        private static native int wasmResourceNew(int rep);

                        @Import(name = "[resource-rep]{name}", module = "[export]{module}")
                        private static native int wasmResourceRep(int handle);

                        @Import(name = "[resource-drop]{name}", module = "[export]{module}")
                        private static native void wasmResourceDrop(int handle);

                        public final void close() {{
                            if (handle != 0) {{
                                int h = handle;
                                handle = 0;
                                wasmResourceDrop(h);
                            }}
                        }}

                        protected void onDrop() {{}}

                        @Export(name = "{dtor}")
                        private static void wasmDtor(int rep) {{
                            Object value = {world}ResourceTable.remove(rep);
                            if (value != null) {{
                                (({java_name}) value).handle = 0;
                                (({java_name}) value).rep = 0;
                                (({java_name}) value).onDrop();
                            }}
                        }}

                        {body}
                    }}
                    "#
                )
            }
        }
    }

    fn add_interface_fragment(mut self) {
        self.flush_resources();
        self.r#gen
            .interface_fragments
            .entry(self.name.to_owned())
            .or_default()
            .push(InterfaceFragment {
                src: self.src,
                stub: self.stub,
            });
    }

    fn add_world_fragment(mut self) {
        self.flush_resources();
        self.r#gen.world_fragments.push(InterfaceFragment {
            src: self.src,
            stub: self.stub,
        });
    }

    fn import(&mut self, module: &str, func: &Function) {
        self.generate_payloads(func);

        let is_method = Self::is_method(func);
        let mut bindgen = FunctionBindgen::new(
            self,
            &func.name,
            func.params
                .iter()
                .enumerate()
                .map(|(i, param)| {
                    if is_method && i == 0 {
                        "this".to_owned()
                    } else {
                        param.name.to_java_ident()
                    }
                })
                .collect(),
        );

        let async_ = func.kind.is_async();
        let variant = if async_ {
            AbiVariant::GuestImportAsync
        } else {
            AbiVariant::GuestImport
        };
        bindgen.async_import = async_;
        bindgen.async_has_result = func.result.is_some();

        abi::call(
            bindgen.r#gen.resolve,
            bindgen.r#gen.world,
            variant,
            LiftLower::LowerArgsLiftResults,
            func,
            &mut bindgen,
            async_,
        );

        let src = bindgen.src;

        let cleanup_list = if bindgen.needs_cleanup_list {
            self.r#gen.needs_cleanup = true;

            format!(
                "ArrayList<{}Cleanup> cleanupList = new ArrayList<>();\n",
                self.r#gen.qualifier()
            )
        } else {
            String::new()
        };

        let name = &func.name;
        let import_prefix = if async_ { "[async-lower]" } else { "" };
        self.r#gen.needs_async |= async_;

        let sig = self.resolve.wasm_signature(self.world, variant, func);

        let result_type = match &sig.results[..] {
            [] => "void",
            [result] => wasm_type(*result),
            _ => unreachable!(),
        };

        let camel_name = func.name.to_upper_camel_case();

        let params = sig
            .params
            .iter()
            .enumerate()
            .map(|(i, param)| {
                let ty = wasm_type(*param);
                format!("{ty} p{i}")
            })
            .collect::<Vec<_>>()
            .join(", ");

        let sig = self.sig_string(func, false);

        let qualifier = self.r#gen.qualifier();
        let (blocking_src, subtask_src) = match src.split(SPLIT).collect::<Vec<_>>()[..] {
            [before, status, after] => {
                let tail = if func.result.is_none() {
                    "return null;"
                } else {
                    ""
                };
                (
                    format!("{before}{qualifier}Async.awaitSubtask({status});{after}"),
                    Some(format!(
                        "{before}return new {qualifier}Async.Subtask<>({status}, () -> {{ {after} {tail} }});"
                    )),
                )
            }
            _ => (src.to_string(), None),
        };

        let mut code = format!(
            r#"@Import(name = "{import_prefix}{name}", module = "{module}")
               private static native {result_type} wasmImport{camel_name}({params});

               {sig} {{
                   {cleanup_list} {blocking_src}
               }}
            "#
        );
        if let Some(subtask_src) = subtask_src {
            let sig = self.sig_string_with(func, false, true);
            code.push_str(&format!(
                "
               {sig} {{
                   {cleanup_list} {subtask_src}
               }}
            "
            ));
        }
        self.push_member(func, &code);
    }

    fn export(&mut self, interface_name: Option<&str>, func: &Function) {
        self.generate_payloads(func);

        let async_ = func.kind.is_async();
        let variant = if async_ {
            AbiVariant::GuestExportAsyncStackful
        } else {
            AbiVariant::GuestExport
        };
        let sig = self.resolve.wasm_signature(self.world, variant, func);

        let core_name = func.legacy_core_export_name(interface_name);
        let export_name = if async_ {
            format!("[async-lift-stackful]{core_name}")
        } else {
            core_name.to_string()
        };
        self.r#gen.needs_async |= async_;

        let mut bindgen = FunctionBindgen::new(
            self,
            &func.name,
            (0..sig.params.len()).map(|i| format!("p{i}")).collect(),
        );

        abi::call(
            bindgen.r#gen.resolve,
            bindgen.r#gen.world,
            variant,
            LiftLower::LiftArgsLowerResults,
            func,
            &mut bindgen,
            async_,
        );

        assert!(async_ || !bindgen.needs_cleanup_list);

        let needs_cleanup_list = bindgen.needs_cleanup_list;
        let src = bindgen.src;
        let task_return = bindgen.task_return;

        let cleanup_list = if needs_cleanup_list {
            self.r#gen.needs_cleanup = true;

            format!(
                "ArrayList<{}Cleanup> cleanupList = new ArrayList<>();\n",
                self.r#gen.qualifier()
            )
        } else {
            String::new()
        };

        let result_type = match &sig.results[..] {
            [] => "void",
            [result] => wasm_type(*result),
            _ => unreachable!(),
        };

        let camel_name = func.name.to_upper_camel_case();

        let params = sig
            .params
            .iter()
            .enumerate()
            .map(|(i, param)| {
                let ty = wasm_type(*param);
                format!("{ty} p{i}")
            })
            .collect::<Vec<_>>()
            .join(", ");

        let task_return_decl = match task_return {
            Some(task_return) => {
                let module = interface_name.unwrap_or("$root");
                let params = task_return
                    .iter()
                    .enumerate()
                    .map(|(i, ty)| format!("{} p{i}", wasm_type(*ty)))
                    .collect::<Vec<_>>()
                    .join(", ");
                let name = &func.name;
                format!(
                    r#"@Import(name = "[task-return]{name}", module = "[export]{module}")
                    private static native void wasmTaskReturn{camel_name}({params});
                    "#
                )
            }
            None => String::new(),
        };

        uwrite!(
            self.src,
            r#"
            {task_return_decl}

            @Export(name = "{export_name}")
            private static {result_type} wasmExport{camel_name}({params}) {{
                {cleanup_list}
                {src}
            }}
            "#
        );

        if !async_ && abi::guest_export_needs_post_return(self.resolve, func) {
            let params = sig
                .results
                .iter()
                .enumerate()
                .map(|(i, param)| {
                    let ty = wasm_type(*param);
                    format!("{ty} p{i}")
                })
                .collect::<Vec<_>>()
                .join(", ");

            let mut bindgen = FunctionBindgen::new(
                self,
                "INVALID",
                (0..sig.results.len()).map(|i| format!("p{i}")).collect(),
            );

            abi::post_return(
                bindgen.r#gen.resolve,
                bindgen.r#gen.world,
                func,
                &mut bindgen,
            );

            let src = bindgen.src;

            uwrite!(
                self.src,
                r#"
                @Export(name = "cabi_post_{export_name}")
                private static void wasmExport{camel_name}PostReturn({params}) {{
                    {src}
                }}
                "#
            );
        }

        if Self::is_method(func) {
            let sig = self.sig_string(func, false);
            let sig = sig.replacen("public ", "public abstract ", 1);
            self.push_member(func, &format!("{sig};\n"));
        } else if self.r#gen.opts.generate_stub {
            let sig = self.sig_string(func, true);

            uwrite!(
                self.stub,
                r#"
                {sig} {{
                    throw new RuntimeException("todo");
                }}
                "#
            );
        }
    }

    fn type_name(&mut self, ty: &Type) -> String {
        self.type_name_with_qualifier(ty, false)
    }

    fn type_name_with_qualifier(&mut self, ty: &Type, qualifier: bool) -> String {
        match ty {
            Type::Bool => "boolean".into(),
            Type::U8 | Type::S8 => "byte".into(),
            Type::U16 | Type::S16 => "short".into(),
            Type::U32 | Type::S32 | Type::Char => "int".into(),
            Type::U64 | Type::S64 => "long".into(),
            Type::F32 => "float".into(),
            Type::F64 => "double".into(),
            Type::String => "String".into(),
            Type::ErrorContext => {
                self.r#gen.needs_error_context = true;
                format!("{}ErrorContext", self.r#gen.qualifier())
            }
            Type::Id(id) => {
                let ty = &self.resolve.types[*id];
                match &ty.kind {
                    TypeDefKind::Type(ty) => self.type_name_with_qualifier(ty, qualifier),
                    TypeDefKind::List(ty) | TypeDefKind::FixedLengthList(ty, _) => {
                        if is_primitive(ty) {
                            format!("{}[]", self.type_name(ty))
                        } else {
                            format!("ArrayList<{}>", self.type_name_boxed(ty, qualifier))
                        }
                    }
                    TypeDefKind::Map(key, value) => format!(
                        "HashMap<{}, {}>",
                        self.type_name_boxed(key, qualifier),
                        self.type_name_boxed(value, qualifier)
                    ),
                    TypeDefKind::Tuple(tuple) => {
                        let count = tuple.types.len();
                        self.r#gen.tuple_counts.insert(count);

                        let params = if count == 0 {
                            String::new()
                        } else {
                            format!(
                                "<{}>",
                                tuple
                                    .types
                                    .iter()
                                    .map(|ty| self.type_name_boxed(ty, qualifier))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            )
                        };

                        format!("{}Tuple{count}{params}", self.r#gen.qualifier())
                    }
                    TypeDefKind::Future(payload) | TypeDefKind::Stream(payload) => {
                        let kind = if matches!(ty.kind, TypeDefKind::Future(_)) {
                            "Future"
                        } else {
                            "Stream"
                        };
                        let element = match payload {
                            Some(payload) => self.type_name_boxed(payload, qualifier),
                            None => {
                                self.r#gen.tuple_counts.insert(0);
                                format!("{}Tuple0", self.r#gen.qualifier())
                            }
                        };
                        format!("{}{kind}Reader<{element}>", self.r#gen.qualifier())
                    }
                    TypeDefKind::Option(ty) => format!(
                        "java.util.Optional<{}>",
                        self.type_name_boxed(ty, qualifier)
                    ),
                    TypeDefKind::Result(result) => {
                        self.r#gen.needs_result = true;
                        let mut name = |ty: &Option<Type>| {
                            ty.as_ref()
                                .map(|ty| self.type_name_boxed(ty, qualifier))
                                .unwrap_or_else(|| {
                                    self.r#gen.tuple_counts.insert(0);

                                    format!("{}Tuple0", self.r#gen.qualifier())
                                })
                        };
                        let ok = name(&result.ok);
                        let err = name(&result.err);

                        format!("{}Result<{ok}, {err}>", self.r#gen.qualifier())
                    }
                    TypeDefKind::Handle(Handle::Own(id) | Handle::Borrow(id)) => {
                        self.type_name_with_qualifier(&Type::Id(*id), qualifier)
                    }
                    _ => {
                        if let Some(name) = &ty.name {
                            let owner = match &ty.owner {
                                TypeOwner::Interface(id) => self
                                    .r#gen
                                    .interface_names
                                    .get(id)
                                    .map(|n| n.as_str())
                                    .unwrap_or(self.name),
                                _ => self.name,
                            }
                            .to_string();
                            format!(
                                "{}{}",
                                self.qualifier(qualifier, ty),
                                self.type_ident(&owner, name)
                            )
                        } else {
                            unreachable!()
                        }
                    }
                }
            }
        }
    }

    fn type_name_boxed(&mut self, ty: &Type, qualifier: bool) -> String {
        match ty {
            Type::Bool => "Boolean".into(),
            Type::U8 | Type::S8 => "Byte".into(),
            Type::U16 | Type::S16 => "Short".into(),
            Type::U32 | Type::S32 | Type::Char => "Integer".into(),
            Type::U64 | Type::S64 => "Long".into(),
            Type::F32 => "Float".into(),
            Type::F64 => "Double".into(),
            Type::Id(id) => {
                let def = &self.resolve.types[*id];
                match &def.kind {
                    TypeDefKind::Type(ty) => self.type_name_boxed(ty, qualifier),
                    _ => self.type_name_with_qualifier(ty, qualifier),
                }
            }
            _ => self.type_name_with_qualifier(ty, qualifier),
        }
    }

    fn print_docs(&mut self, docs: &Docs) {
        if let Some(docs) = &docs.contents {
            let lines = docs
                .trim()
                .lines()
                .map(|line| format!("* {}", line.replace("*/", "*&#47;")))
                .collect::<Vec<_>>()
                .join("\n");

            uwrite!(
                self.src,
                "
                /**
                 {lines}
                 */
                "
            )
        }
    }

    fn non_empty_type<'a>(&self, ty: Option<&'a Type>) -> Option<&'a Type> {
        if let Some(ty) = ty {
            let id = match ty {
                Type::Id(id) => *id,
                _ => return Some(ty),
            };
            match &self.resolve.types[id].kind {
                TypeDefKind::Type(t) => self.non_empty_type(Some(t)).map(|_| ty),
                TypeDefKind::Record(r) => (!r.fields.is_empty()).then_some(ty),
                TypeDefKind::Tuple(t) => (!t.types.is_empty()).then_some(ty),
                _ => Some(ty),
            }
        } else {
            None
        }
    }

    fn sig_string(&mut self, func: &Function, qualifier: bool) -> String {
        self.sig_string_with(func, qualifier, false)
    }

    // With `subtask`, the signature is that of the non-blocking `<name>Async` variant of an async import.
    fn sig_string_with(&mut self, func: &Function, qualifier: bool, subtask: bool) -> String {
        let is_method = Self::is_method(func);
        let name = match (&func.kind, resource_name(self.resolve, func)) {
            (FunctionKind::Freestanding | FunctionKind::AsyncFreestanding, _) => {
                func.name.to_java_ident()
            }
            (_, _) if Self::is_method(func) => member_name(func).to_java_ident(),
            // Exported statics and constructors are implemented by static
            // functions in the `*Impl` class, so they need unique names.
            (_, Some(resource)) if self.direction == Direction::Export => format!(
                "{}{}",
                resource.to_lower_camel_case(),
                member_name(func).to_upper_camel_case()
            ),
            (FunctionKind::Getter | FunctionKind::Setter, _) => member_name(func).to_java_ident(),
            _ => member_name(func).to_java_ident(),
        };

        let name = if subtask {
            format!("{name}Async")
        } else {
            name
        };

        let result_type = match (&func.result, subtask) {
            (None, false) => "void".into(),
            (Some(ty), false) => self.type_name_with_qualifier(ty, qualifier),
            (result, true) => {
                let boxed = match result {
                    None => "Void".to_owned(),
                    Some(ty) => self.type_name_boxed(ty, true),
                };
                format!("{}Async.Subtask<{boxed}>", self.r#gen.qualifier())
            }
        };

        let params = func
            .params
            .iter()
            .skip(usize::from(is_method))
            .map(|param| {
                let ty = self.type_name_with_qualifier(&param.ty, qualifier);
                let name = param.name.to_java_ident();
                format!("{ty} {name}")
            })
            .collect::<Vec<_>>()
            .join(", ");

        let modifier = if is_method { "public" } else { "public static" };
        format!("{modifier} {result_type} {name}({params})")
    }
}

impl<'a> wit_bindgen_core::InterfaceGenerator<'a> for InterfaceGenerator<'a> {
    fn resolve(&self) -> &'a Resolve {
        self.resolve
    }

    fn type_record(&mut self, _id: TypeId, name: &str, record: &Record, docs: &Docs) {
        self.print_docs(docs);

        let name = self.type_ident(self.name, name);

        let parameters = record
            .fields
            .iter()
            .map(|field| {
                format!(
                    "{} {}",
                    self.type_name(&field.ty),
                    field.name.to_java_ident()
                )
            })
            .collect::<Vec<_>>()
            .join(", ");

        let body = if record.fields.is_empty() {
            format!("public static final {name} INSTANCE = new {name}();")
        } else {
            String::new()
        };

        uwrite!(
            self.src,
            "
            public record {name}({parameters}) {{
                {body}
            }}
            "
        );
    }

    fn type_resource(&mut self, id: TypeId, name: &str, docs: &Docs) {
        _ = docs;
        self.r#gen.needs_resources = true;
        self.r#gen.resources.insert(id, self.direction);
        self.resource_defs.push(ResourceDef {
            id,
            name: name.to_owned(),
            body: String::new(),
        });
    }

    fn type_flags(&mut self, _id: TypeId, name: &str, flags: &Flags, docs: &Docs) {
        self.print_docs(docs);

        let name = self.type_ident(self.name, name);

        let ty = match flags.repr() {
            FlagsRepr::U8 => "byte",
            FlagsRepr::U16 => "short",
            FlagsRepr::U32(1) => "int",
            FlagsRepr::U32(2) => "long",
            repr => todo!("flags {repr:?}"),
        };

        let flags = flags
            .flags
            .iter()
            .enumerate()
            .map(|(i, flag)| {
                let flag_name = flag.name.to_shouty_snake_case();
                let suffix = if matches!(flags.repr(), FlagsRepr::U32(2)) {
                    "L"
                } else {
                    ""
                };
                format!(
                    "public static final {name} {flag_name} = new {name}(({ty}) (1{suffix} << {i}));"
                )
            })
            .collect::<Vec<_>>()
            .join("\n");

        uwrite!(
            self.src,
            "
            public static final class {name} {{
                public final {ty} value;

                public {name}({ty} value) {{
                    this.value = value;
                }}

                {flags}
            }}
            "
        );
    }

    fn type_tuple(&mut self, id: TypeId, _name: &str, _tuple: &Tuple, _docs: &Docs) {
        self.type_name(&Type::Id(id));
    }

    fn type_variant(&mut self, id: TypeId, name: &str, variant: &Variant, docs: &Docs) {
        self.print_docs(docs);

        let name = self.type_ident(self.name, name);
        let tag_type = int_type(variant.tag());

        let case_classes = variant
            .cases
            .iter()
            .map(|case| self.variant_case_class(id, &case.name))
            .collect::<Vec<_>>();

        let classes = variant
            .cases
            .iter()
            .enumerate()
            .map(|(i, case)| {
                let class = &case_classes[i];
                let parameter = if let Some(ty) = self.non_empty_type(case.ty.as_ref()) {
                    format!("{} value", self.type_name_with_qualifier(ty, true))
                } else {
                    String::new()
                };
                format!(
                    "public record {class}({parameter}) implements {name} {{
                         public {tag_type} tag() {{ return {i}; }}
                     }}
                    "
                )
            })
            .collect::<Vec<_>>()
            .join("\n");

        let constructors = variant
            .cases
            .iter()
            .enumerate()
            .map(|(i, case)| {
                let case_name = case.name.to_java_ident();
                let class = &case_classes[i];
                let (parameter, argument) = if let Some(ty) = self.non_empty_type(case.ty.as_ref())
                {
                    (
                        format!("{} {case_name}", self.type_name_with_qualifier(ty, true)),
                        case_name.deref(),
                    )
                } else {
                    (String::new(), "")
                };

                format!(
                    "static {name} {case_name}({parameter}) {{
                         return new {class}({argument});
                     }}
                    "
                )
            })
            .collect::<Vec<_>>()
            .join("\n");

        let permits = case_classes
            .iter()
            .map(|class| format!("{name}.{class}"))
            .collect::<Vec<_>>()
            .join(", ");

        uwrite!(
            self.src,
            "
            public sealed interface {name} permits {permits} {{
                {tag_type} tag();

                {constructors}
                {classes}
            }}
            "
        );
    }

    fn type_option(&mut self, id: TypeId, _name: &str, _payload: &Type, _docs: &Docs) {
        self.type_name(&Type::Id(id));
    }

    fn type_result(&mut self, id: TypeId, _name: &str, _result: &Result_, _docs: &Docs) {
        self.type_name(&Type::Id(id));
    }

    fn type_enum(&mut self, _id: TypeId, name: &str, enum_: &Enum, docs: &Docs) {
        self.print_docs(docs);

        let name = self.type_ident(self.name, name);

        let cases = enum_
            .cases
            .iter()
            .map(|case| case.name.to_shouty_snake_case())
            .collect::<Vec<_>>()
            .join(", ");

        uwrite!(
            self.src,
            "
            public static enum {name} {{
                {cases}
            }}
            "
        );
    }

    fn type_alias(&mut self, id: TypeId, _name: &str, _ty: &Type, _docs: &Docs) {
        self.type_name(&Type::Id(id));
    }

    fn type_list(&mut self, id: TypeId, _name: &str, _ty: &Type, _docs: &Docs) {
        self.type_name(&Type::Id(id));
    }

    fn type_fixed_length_list(
        &mut self,
        id: TypeId,
        _name: &str,
        _ty: &Type,
        _size: u32,
        _docs: &Docs,
    ) {
        self.type_name(&Type::Id(id));
    }

    fn type_map(&mut self, id: TypeId, _name: &str, _key: &Type, _value: &Type, _docs: &Docs) {
        self.type_name(&Type::Id(id));
    }

    fn type_future(&mut self, id: TypeId, _name: &str, _ty: &Option<Type>, _docs: &Docs) {
        self.type_name(&Type::Id(id));
    }

    fn type_stream(&mut self, id: TypeId, _name: &str, _ty: &Option<Type>, _docs: &Docs) {
        self.type_name(&Type::Id(id));
    }

    fn type_builtin(&mut self, _id: TypeId, _name: &str, _ty: &Type, _docs: &Docs) {
        unimplemented!();
    }
}

struct Block {
    body: String,
    results: Vec<String>,
    element: String,
    base: String,
    map_key: String,
    map_value: String,
}

struct Cleanup {
    address: String,
    size: String,
    align: usize,
}

struct BlockStorage {
    body: String,
    element: String,
    base: String,
    map_key: String,
    map_value: String,
    cleanup: Vec<Cleanup>,
}

struct FunctionBindgen<'a, 'b> {
    // When set, deallocation only drops handles and leaves memory to the caller.
    keep_memory: bool,
    r#gen: &'b mut InterfaceGenerator<'a>,
    func_name: &'b str,
    params: Box<[String]>,
    src: String,
    locals: Ns,
    block_storage: Vec<BlockStorage>,
    blocks: Vec<Block>,
    payloads: Vec<String>,
    cleanup: Vec<Cleanup>,
    needs_cleanup_list: bool,
    async_import: bool,
    async_ret_areas: Vec<(String, usize, usize)>,
    async_has_result: bool,
    task_return: Option<Vec<WasmType>>,
}

impl<'a, 'b> FunctionBindgen<'a, 'b> {
    fn new(
        r#gen: &'b mut InterfaceGenerator<'a>,
        func_name: &'b str,
        params: Box<[String]>,
    ) -> FunctionBindgen<'a, 'b> {
        Self {
            r#gen,
            func_name,
            params,
            src: String::new(),
            locals: Ns::default(),
            block_storage: Vec::new(),
            blocks: Vec::new(),
            payloads: Vec::new(),
            cleanup: Vec::new(),
            needs_cleanup_list: false,
            keep_memory: false,
            async_import: false,
            async_ret_areas: Vec::new(),
            async_has_result: false,
            task_return: None,
        }
    }

    fn lower_variant(
        &mut self,
        sealed: Option<&Type>,
        cases: &[(&str, Option<Type>)],
        lowered_types: &[WasmType],
        op: &str,
        results: &mut Vec<String>,
    ) {
        let tag_call = if sealed.is_some() { "()" } else { "" };
        let blocks = self
            .blocks
            .drain(self.blocks.len() - cases.len()..)
            .collect::<Vec<_>>();

        let payloads = self
            .payloads
            .drain(self.payloads.len() - cases.len()..)
            .collect::<Vec<_>>();

        let lowered = lowered_types
            .iter()
            .map(|_| self.locals.tmp("lowered"))
            .collect::<Vec<_>>();

        results.extend(lowered.iter().cloned());

        let declarations = lowered
            .iter()
            .zip(lowered_types)
            .map(|(lowered, ty)| format!("{} {lowered};", wasm_type(*ty)))
            .collect::<Vec<_>>()
            .join("\n");

        let cases = cases
            .iter()
            .zip(blocks)
            .zip(payloads)
            .enumerate()
            .map(
                |(i, (((name, ty), Block { body, results, .. }), payload))| {
                    let payload = if let Some(ty) = self.r#gen.non_empty_type(ty.as_ref()) {
                        let ty = self.r#gen.type_name(ty);
                        if let Some(sealed) = sealed {
                            let class = match sealed {
                                Type::Id(id) => self.r#gen.variant_case_class(*id, name),
                                _ => unreachable!(),
                            };
                            let sealed = self.r#gen.type_name(sealed);
                            format!("{ty} {payload} = (({sealed}.{class}) ({op})).value();")
                        } else {
                            let name = name.to_upper_camel_case();
                            format!("{ty} {payload} = ({op}).get{name}();")
                        }
                    } else {
                        String::new()
                    };

                    let assignments = lowered
                        .iter()
                        .zip(&results)
                        .map(|(lowered, result)| format!("{lowered} = {result};\n"))
                        .collect::<Vec<_>>()
                        .concat();

                    format!(
                        "case {i}: {{
                         {payload}
                         {body}
                         {assignments}
                         break;
                     }}"
                    )
                },
            )
            .collect::<Vec<_>>()
            .join("\n");

        uwrite!(
            self.src,
            r#"
            {declarations}

            switch (({op}).tag{tag_call}) {{
                {cases}

                default: throw new AssertionError("invalid discriminant: " + ({op}).tag{tag_call});
            }}
            "#
        );
    }

    fn lift_variant(
        &mut self,
        ty: &Type,
        cases: &[(&str, Option<Type>)],
        op: &str,
        results: &mut Vec<String>,
    ) {
        let blocks = self
            .blocks
            .drain(self.blocks.len() - cases.len()..)
            .collect::<Vec<_>>();

        let ty = self.r#gen.type_name(ty);
        let generics_position = ty.find('<');
        let lifted = self.locals.tmp("lifted");

        let cases = cases
            .iter()
            .zip(blocks)
            .enumerate()
            .map(|(i, ((case_name, case_ty), Block { body, results, .. }))| {
                let payload = if self.r#gen.non_empty_type(case_ty.as_ref()).is_some() {
                    results.into_iter().next().unwrap()
                } else if generics_position.is_some() {
                    if let Some(ty) = case_ty.as_ref() {
                        format!("{}.INSTANCE", self.r#gen.type_name(ty))
                    } else {
                        format!("{}Tuple0.INSTANCE", self.r#gen.r#gen.qualifier())
                    }
                } else {
                    String::new()
                };

                let method = case_name.to_java_ident();

                let call = if let Some(position) = generics_position {
                    let (ty, generics) = ty.split_at(position);
                    format!("{ty}.{generics}{method}")
                } else {
                    format!("{ty}.{method}")
                };

                format!(
                    "case {i}: {{
                         {body}
                         {lifted} = {call}({payload});
                         break;
                     }}"
                )
            })
            .collect::<Vec<_>>()
            .join("\n");

        uwrite!(
            self.src,
            r#"
            {ty} {lifted};

            switch ({op}) {{
                {cases}

                default: throw new AssertionError("invalid discriminant: " + ({op}));
            }}
            "#
        );

        results.push(lifted);
    }
}

impl Bindgen for FunctionBindgen<'_, '_> {
    type Operand = String;

    fn emit(
        &mut self,
        _resolve: &Resolve,
        inst: &Instruction<'_>,
        operands: &mut Vec<String>,
        results: &mut Vec<String>,
    ) {
        let qualifier = self.r#gen.r#gen.qualifier();

        match inst {
            Instruction::GetArg { nth } => results.push(self.params[*nth].clone()),
            Instruction::I32Const { val } => results.push(val.to_string()),
            Instruction::ConstZero { tys } => results.extend(tys.iter().map(|ty| {
                match ty {
                    WasmType::I32 => "0",
                    WasmType::I64 => "0L",
                    WasmType::F32 => "0.0F",
                    WasmType::F64 => "0.0D",
                    WasmType::Pointer => "0",
                    WasmType::PointerOrI64 => "0L",
                    WasmType::Length => "0",
                }
                .to_owned()
            })),

            // TODO: checked
            Instruction::U8FromI32 => results.push(format!("(byte) ({})", operands[0])),
            Instruction::S8FromI32 => results.push(format!("(byte) ({})", operands[0])),
            Instruction::U16FromI32 => results.push(format!("(short) ({})", operands[0])),
            Instruction::S16FromI32 => results.push(format!("(short) ({})", operands[0])),

            Instruction::I32FromU8 => results.push(format!("((int) ({})) & 0xFF", operands[0])),
            Instruction::I32FromU16 => results.push(format!("((int) ({})) & 0xFFFF", operands[0])),

            Instruction::I32FromS8 | Instruction::I32FromS16 => {
                results.push(format!("(int) ({})", operands[0]))
            }

            Instruction::CharFromI32
            | Instruction::I32FromChar
            | Instruction::U32FromI32
            | Instruction::S32FromI32
            | Instruction::S64FromI64
            | Instruction::U64FromI64
            | Instruction::I32FromU32
            | Instruction::I32FromS32
            | Instruction::I64FromS64
            | Instruction::I64FromU64
            | Instruction::CoreF32FromF32
            | Instruction::CoreF64FromF64
            | Instruction::F32FromCoreF32
            | Instruction::F64FromCoreF64 => results.push(operands[0].clone()),

            Instruction::Bitcasts { casts } => results.extend(
                casts
                    .iter()
                    .zip(operands)
                    .map(|(cast, op)| perform_cast(op, cast)),
            ),

            Instruction::I32FromBool => {
                results.push(format!("({} ? 1 : 0)", operands[0]));
            }
            Instruction::BoolFromI32 => results.push(format!("({} != 0)", operands[0])),

            // TODO: checked
            Instruction::FlagsLower { flags, .. } => match flags_repr(flags) {
                Int::U8 | Int::U16 | Int::U32 => {
                    results.push(format!("({}).value", operands[0]));
                }
                Int::U64 => {
                    let op = &operands[0];
                    results.push(format!("(int) (({op}).value & 0xffffffffL)"));
                    results.push(format!("(int) ((({op}).value >>> 32) & 0xffffffffL)"));
                }
            },

            Instruction::FlagsLift { flags, ty, .. } => match flags_repr(flags) {
                Int::U8 | Int::U16 | Int::U32 => {
                    results.push(format!(
                        "new {}(({}) {})",
                        self.r#gen.type_name(&Type::Id(*ty)),
                        int_type(flags_repr(flags)),
                        operands[0]
                    ));
                }
                Int::U64 => {
                    results.push(format!(
                        "new {}(((long) ({})) | (((long) ({})) << 32))",
                        self.r#gen.type_name(&Type::Id(*ty)),
                        operands[0],
                        operands[1]
                    ));
                }
            },

            Instruction::HandleLower { handle, .. } => {
                let method = match handle {
                    Handle::Own(_) => "takeHandle",
                    Handle::Borrow(_) => "borrowHandle",
                };
                results.push(format!("({}).{method}()", operands[0]));
            }

            Instruction::HandleLift { handle, .. } => {
                let (Handle::Own(resource) | Handle::Borrow(resource)) = handle;
                let method = match handle {
                    Handle::Own(_) => "fromOwn",
                    Handle::Borrow(_) => "fromBorrow",
                };
                let ty = self.r#gen.type_name(&Type::Id(*resource));
                results.push(format!("{ty}.{method}({})", operands[0]));
            }

            Instruction::RecordLower { record, .. } => {
                let op = &operands[0];
                for field in record.fields.iter() {
                    results.push(format!("({op}).{}()", field.name.to_java_ident()));
                }
            }
            Instruction::RecordLift { ty, .. } | Instruction::TupleLift { ty, .. } => {
                let ops = operands
                    .iter()
                    .map(|op| op.to_string())
                    .collect::<Vec<_>>()
                    .join(", ");

                results.push(format!(
                    "new {}({ops})",
                    self.r#gen.type_name(&Type::Id(*ty))
                ));
            }

            Instruction::TupleLower { tuple, .. } => {
                let op = &operands[0];
                for i in 0..tuple.types.len() {
                    results.push(format!("({op}).f{i}"));
                }
            }

            Instruction::VariantPayloadName => {
                let payload = self.locals.tmp("payload");
                results.push(payload.clone());
                self.payloads.push(payload);
            }

            Instruction::VariantLower {
                variant,
                ty,
                results: lowered_types,
                ..
            } => self.lower_variant(
                Some(&Type::Id(*ty)),
                &variant
                    .cases
                    .iter()
                    .map(|case| (case.name.deref(), case.ty))
                    .collect::<Vec<_>>(),
                lowered_types,
                &operands[0],
                results,
            ),

            Instruction::VariantLift { variant, ty, .. } => self.lift_variant(
                &Type::Id(*ty),
                &variant
                    .cases
                    .iter()
                    .map(|case| (case.name.deref(), case.ty))
                    .collect::<Vec<_>>(),
                &operands[0],
                results,
            ),

            Instruction::OptionLower {
                results: lowered_types,
                payload,
                ..
            } => {
                let some = self.blocks.pop().unwrap();
                let none = self.blocks.pop().unwrap();
                let some_payload = self.payloads.pop().unwrap();
                let none_payload = self.payloads.pop().unwrap();

                let lowered = lowered_types
                    .iter()
                    .map(|_| self.locals.tmp("lowered"))
                    .collect::<Vec<_>>();

                results.extend(lowered.iter().cloned());

                let declarations = lowered
                    .iter()
                    .zip(lowered_types.iter())
                    .map(|(lowered, ty)| format!("{} {lowered};", wasm_type(*ty)))
                    .collect::<Vec<_>>()
                    .join("\n");

                let op = &operands[0];

                let mut block = |ty: Option<&Type>, Block { body, results, .. }, payload| {
                    let payload = if let Some(ty) = self.r#gen.non_empty_type(ty) {
                        let ty = self.r#gen.type_name(ty);

                        format!("{ty} {payload} = ({op}).get();")
                    } else {
                        String::new()
                    };

                    let assignments = lowered
                        .iter()
                        .zip(&results)
                        .map(|(lowered, result)| format!("{lowered} = {result};\n"))
                        .collect::<Vec<_>>()
                        .concat();

                    format!(
                        "{payload}
                         {body}
                         {assignments}"
                    )
                };

                let none = block(None, none, none_payload);
                let some = block(Some(payload), some, some_payload);

                uwrite!(
                    self.src,
                    r#"
                    {declarations}

                    if (!({op}).isPresent()) {{
                        {none}
                    }} else {{
                        {some}
                    }}
                    "#
                );
            }

            Instruction::OptionLift { payload, ty } => {
                let some = self.blocks.pop().unwrap();
                let _none = self.blocks.pop().unwrap();

                let ty = self.r#gen.type_name(&Type::Id(*ty));
                let lifted = self.locals.tmp("lifted");
                let op = &operands[0];

                let payload = if self.r#gen.non_empty_type(Some(*payload)).is_some() {
                    let boxed = self.r#gen.type_name_boxed(payload, true);
                    format!(
                        "java.util.Optional.<{boxed}>of({})",
                        some.results.into_iter().next().unwrap()
                    )
                } else {
                    let boxed = self.r#gen.type_name_boxed(payload, true);
                    format!("java.util.Optional.<{boxed}>of({boxed}.INSTANCE)")
                };

                let some = some.body;

                uwrite!(
                    self.src,
                    r#"
                    {ty} {lifted};

                    switch ({op}) {{
                        case 0: {{
                            {lifted} = java.util.Optional.empty();
                            break;
                        }}

                        case 1: {{
                            {some}
                            {lifted} = {payload};
                            break;
                        }}

                        default: throw new AssertionError("invalid discriminant: " + ({op}));
                    }}
                    "#
                );

                results.push(lifted);
            }

            Instruction::ResultLower {
                results: lowered_types,
                result,
                ..
            } => self.lower_variant(
                None,
                &[("ok", result.ok), ("err", result.err)],
                lowered_types,
                &operands[0],
                results,
            ),

            Instruction::ResultLift { result, ty } => self.lift_variant(
                &Type::Id(*ty),
                &[("ok", result.ok), ("err", result.err)],
                &operands[0],
                results,
            ),

            Instruction::EnumLower { .. } => results.push(format!("{}.ordinal()", operands[0])),

            Instruction::EnumLift { ty, .. } => results.push(format!(
                "{}.values()[{}]",
                self.r#gen.type_name(&Type::Id(*ty)),
                operands[0]
            )),

            Instruction::ListCanonLower { element, realloc } => {
                let op = &operands[0];
                let (size, ty) = list_element_info(element);
                let address = self.locals.tmp("address");
                let ty = ty.to_upper_camel_case();

                uwrite!(
                    self.src,
                    "
                    Address {address} = {qualifier}Memory.malloc({size} * ({op}).length, {size});
                    {qualifier}Memory.put{ty}s({address}, {op}, 0, ({op}).length);
                    "
                );

                if realloc.is_none() {
                    self.cleanup.push(Cleanup {
                        address: format!("{address}.toInt()"),
                        size: format!("{size} * ({op}).length"),
                        align: size,
                    });
                }

                results.push(format!("{address}.toInt()"));
                results.push(format!("({op}).length"));
            }

            Instruction::ListCanonLift { element, .. } => {
                let (size, ty) = list_element_info(element);
                let ty_upper = ty.to_upper_camel_case();
                let array = self.locals.tmp("array");
                let address = &operands[0];
                let length = &operands[1];

                uwrite!(
                    self.src,
                    "
                    {ty}[] {array} = new {ty}[{length}];
                    {qualifier}Memory.get{ty_upper}s(Address.fromInt({address}), {array}, 0, ({array}).length);
                    {qualifier}Memory.free(Address.fromInt({address}), ({array}).length * {size}, {size});
                    "
                );

                results.push(array);
            }

            Instruction::StringLower { realloc } => {
                let op = &operands[0];
                let bytes = self.locals.tmp("bytes");
                let address = self.locals.tmp("address");

                uwrite!(
                    self.src,
                    "
                    byte[] {bytes} = ({op}).getBytes(StandardCharsets.UTF_8);
                    Address {address} = {qualifier}Memory.malloc({bytes}.length, 1);
                    {qualifier}Memory.putBytes({address}, {bytes}, 0, {bytes}.length);
                    "
                );

                if realloc.is_none() {
                    self.cleanup.push(Cleanup {
                        address: format!("{address}.toInt()"),
                        size: format!("{bytes}.length"),
                        align: 1,
                    });
                }

                results.push(format!("{address}.toInt()"));
                results.push(format!("{bytes}.length"));
            }

            Instruction::StringLift { .. } => {
                let bytes = self.locals.tmp("bytes");
                let address = &operands[0];
                let length = &operands[1];

                uwrite!(
                    self.src,
                    "
                    byte[] {bytes} = new byte[{length}];
                    {qualifier}Memory.getBytes(Address.fromInt({address}), {bytes}, 0, {length});
                    {qualifier}Memory.free(Address.fromInt({address}), {length}, 1);
                    "
                );

                results.push(format!("new String({bytes}, StandardCharsets.UTF_8)"));
            }

            Instruction::ListLower { element, realloc } => {
                let Block {
                    body,
                    results: block_results,
                    element: block_element,
                    base,
                    ..
                } = self.blocks.pop().unwrap();
                assert!(block_results.is_empty());

                let op = &operands[0];
                let size = self.r#gen.r#gen.sizes.size(element);
                let align = self.r#gen.r#gen.sizes.align(element);
                let address = self.locals.tmp("address");
                let ty = self.r#gen.type_name(element);
                let index = self.locals.tmp("index");

                uwrite!(
                    self.src,
                    "
                    int {address} = {qualifier}Memory.malloc(({op}).size() * {size}, {align}).toInt();
                    for (int {index} = 0; {index} < ({op}).size(); ++{index}) {{
                        {ty} {block_element} = ({op}).get({index});
                        int {base} = {address} + ({index} * {size});
                        {body}
                    }}
                    ",
                    align = align.align_wasm32(),
                    size = size.size_wasm32()
                );

                if realloc.is_none() {
                    self.cleanup.push(Cleanup {
                        address: address.clone(),
                        size: format!("({op}).size() * {size}", size = size.size_wasm32()),
                        align: align.align_wasm32(),
                    });
                }

                results.push(address);
                results.push(format!("({op}).size()"));
            }

            Instruction::ListLift { element, .. } => {
                let Block {
                    body,
                    results: block_results,
                    base,
                    ..
                } = self.blocks.pop().unwrap();
                let address = &operands[0];
                let length = &operands[1];
                let array = self.locals.tmp("array");
                let ty = self.r#gen.type_name_boxed(element, false);
                let size = self.r#gen.r#gen.sizes.size(element).size_wasm32();
                let align = self.r#gen.r#gen.sizes.align(element).align_wasm32();
                let index = self.locals.tmp("index");

                let result = match &block_results[..] {
                    [result] => result,
                    _ => todo!("result count == {}", results.len()),
                };

                uwrite!(
                    self.src,
                    "
                    ArrayList<{ty}> {array} = new ArrayList<>({length});
                    for (int {index} = 0; {index} < ({length}); ++{index}) {{
                        int {base} = ({address}) + ({index} * {size});
                        {body}
                        {array}.add({result});
                    }}
                    {qualifier}Memory.free(Address.fromInt({address}), ({length}) * {size}, {align});
                    "
                );

                results.push(array);
            }

            Instruction::MapLower {
                key,
                value,
                realloc,
            } => {
                let Block {
                    body,
                    results: block_results,
                    base,
                    map_key,
                    map_value,
                    ..
                } = self.blocks.pop().unwrap();
                assert!(block_results.is_empty());

                let op = &operands[0];
                let entry = self
                    .r#gen
                    .r#gen
                    .sizes
                    .record([*key, *value].iter().copied());
                let size = entry.size.size_wasm32();
                let align = entry.align.align_wasm32();
                let key_ty = self.r#gen.type_name_boxed(key, false);
                let value_ty = self.r#gen.type_name_boxed(value, false);
                let address = self.locals.tmp("address");
                let index = self.locals.tmp("index");
                let entry_var = self.locals.tmp("entry");

                uwrite!(
                    self.src,
                    "
                    int {address} = {qualifier}Memory.malloc(({op}).size() * {size}, {align}).toInt();
                    int {index} = 0;
                    for (Map.Entry<{key_ty}, {value_ty}> {entry_var} : ({op}).entrySet()) {{
                        {key_ty} {map_key} = {entry_var}.getKey();
                        {value_ty} {map_value} = {entry_var}.getValue();
                        int {base} = {address} + ({index} * {size});
                        {body}
                        ++{index};
                    }}
                    "
                );

                if realloc.is_none() {
                    self.cleanup.push(Cleanup {
                        address: address.clone(),
                        size: format!("({op}).size() * {size}"),
                        align,
                    });
                }

                results.push(address);
                results.push(format!("({op}).size()"));
            }

            Instruction::MapLift { key, value, .. } => {
                let Block {
                    body,
                    results: block_results,
                    base,
                    ..
                } = self.blocks.pop().unwrap();
                let address = &operands[0];
                let length = &operands[1];
                let map = self.locals.tmp("map");
                let key_ty = self.r#gen.type_name_boxed(key, false);
                let value_ty = self.r#gen.type_name_boxed(value, false);
                let entry = self
                    .r#gen
                    .r#gen
                    .sizes
                    .record([*key, *value].iter().copied());
                let size = entry.size.size_wasm32();
                let align = entry.align.align_wasm32();
                let index = self.locals.tmp("index");
                let body_key = &block_results[0];
                let body_value = &block_results[1];

                uwrite!(
                    self.src,
                    "
                    HashMap<{key_ty}, {value_ty}> {map} = new HashMap<>({length});
                    for (int {index} = 0; {index} < ({length}); ++{index}) {{
                        int {base} = ({address}) + ({index} * {size});
                        {body}
                        {map}.put({body_key}, {body_value});
                    }}
                    {qualifier}Memory.free(Address.fromInt({address}), ({length}) * {size}, {align});
                    "
                );

                results.push(map);
            }

            Instruction::FixedLengthListLift { element, size, .. } => {
                let result = self.locals.tmp("array");
                if is_primitive(element) {
                    let ty = self.r#gen.type_name(element);
                    let ops = operands
                        .drain(0..(*size as usize))
                        .collect::<Vec<_>>()
                        .join(", ");
                    uwriteln!(self.src, "{ty}[] {result} = new {ty}[] {{ {ops} }};");
                } else {
                    let ty = self.r#gen.type_name_boxed(element, false);
                    uwriteln!(
                        self.src,
                        "ArrayList<{ty}> {result} = new ArrayList<>({size});"
                    );
                    for op in operands.drain(0..(*size as usize)) {
                        uwriteln!(self.src, "{result}.add({op});");
                    }
                }
                results.push(result);
            }

            Instruction::FixedLengthListLower { element, size, .. } => {
                let op = &operands[0];
                let is_prim = is_primitive(element);
                for i in 0..(*size as usize) {
                    if is_prim {
                        results.push(format!("({op})[{i}]"));
                    } else {
                        results.push(format!("({op}).get({i})"));
                    }
                }
            }

            Instruction::FixedLengthListLowerToMemory { element, size, .. } => {
                let Block {
                    body,
                    results: block_results,
                    element: block_element,
                    base,
                    ..
                } = self.blocks.pop().unwrap();
                assert!(block_results.is_empty());

                let op = &operands[0];
                let address = &operands[1];
                let elem_size = self.r#gen.r#gen.sizes.size(element).size_wasm32();
                let ty = self.r#gen.type_name(element);
                let index = self.locals.tmp("index");
                let getter = if is_primitive(element) {
                    format!("({op})[{index}]")
                } else {
                    format!("({op}).get({index})")
                };

                uwrite!(
                    self.src,
                    "
                    for (int {index} = 0; {index} < {size}; ++{index}) {{
                        {ty} {block_element} = {getter};
                        int {base} = ({address}) + ({index} * {elem_size});
                        {body}
                    }}
                    "
                );
            }

            Instruction::FixedLengthListLiftFromMemory { element, size, .. } => {
                let Block {
                    body,
                    results: block_results,
                    base,
                    ..
                } = self.blocks.pop().unwrap();
                let address = &operands[0];
                let array = self.locals.tmp("array");
                let elem_size = self.r#gen.r#gen.sizes.size(element).size_wasm32();
                let index = self.locals.tmp("index");
                let result = &block_results[0];

                if is_primitive(element) {
                    let ty = self.r#gen.type_name(element);
                    uwrite!(
                        self.src,
                        "
                        {ty}[] {array} = new {ty}[{size}];
                        for (int {index} = 0; {index} < {size}; ++{index}) {{
                            int {base} = ({address}) + ({index} * {elem_size});
                            {body}
                            {array}[{index}] = {result};
                        }}
                        "
                    );
                } else {
                    let ty = self.r#gen.type_name_boxed(element, false);
                    uwrite!(
                        self.src,
                        "
                        ArrayList<{ty}> {array} = new ArrayList<>({size});
                        for (int {index} = 0; {index} < {size}; ++{index}) {{
                            int {base} = ({address}) + ({index} * {elem_size});
                            {body}
                            {array}.add({result});
                        }}
                        "
                    );
                }

                results.push(array);
            }

            Instruction::IterElem { .. } => {
                results.push(self.block_storage.last().unwrap().element.clone())
            }

            Instruction::IterMapKey { .. } => {
                results.push(self.block_storage.last().unwrap().map_key.clone())
            }

            Instruction::IterMapValue { .. } => {
                results.push(self.block_storage.last().unwrap().map_value.clone())
            }

            Instruction::IterBasePointer => {
                results.push(self.block_storage.last().unwrap().base.clone())
            }

            Instruction::CallWasm { sig, .. } => {
                let assignment = match &sig.results[..] {
                    [result] => {
                        let ty = wasm_type(*result);
                        let result = self.locals.tmp("result");
                        let assignment = format!("{ty} {result} = ");
                        results.push(result);
                        assignment
                    }

                    [] => String::new(),

                    _ => unreachable!(),
                };

                let func_name = self.func_name.to_upper_camel_case();

                let operands = operands.join(", ");

                uwriteln!(self.src, "{assignment} wasmImport{func_name}({operands});");

                if self.async_import {
                    let status = results.last().unwrap();
                    uwriteln!(self.src, "{SPLIT}{status}{SPLIT}");
                }
            }

            Instruction::CallInterface { func, .. } => {
                let (assignment, destructure) = match &func.result {
                    None => (String::new(), String::new()),
                    Some(ty) => {
                        let ty = self.r#gen.type_name(ty);
                        let result = self.locals.tmp("result");
                        let assignment = format!("{ty} {result} = ");
                        results.push(result);
                        (assignment, String::new())
                    }
                };

                let module = self.r#gen.name;
                let resource = resource_name(self.r#gen.resolve, func);

                let call = match (&func.kind, &resource) {
                    (_, _) if InterfaceGenerator::is_method(func) => {
                        let name = member_name(func).to_java_ident();
                        let args = operands[1..].join(", ");
                        format!("({}).{name}({args})", operands[0])
                    }
                    (_, Some(resource)) => {
                        let name = format!(
                            "{}{}",
                            resource.to_lower_camel_case(),
                            member_name(func).to_upper_camel_case()
                        );
                        format!("{module}Impl.{name}({})", operands.join(", "))
                    }
                    _ => {
                        let name = if func.kind.accessor().is_some() {
                            member_name(func).to_java_ident()
                        } else {
                            func.name.to_java_ident()
                        };
                        format!("{module}Impl.{name}({})", operands.join(", "))
                    }
                };

                uwrite!(
                    self.src,
                    "
                    {assignment}{call};
                    {destructure}
                    "
                );
            }

            Instruction::Return { amt, .. } => {
                for Cleanup {
                    address,
                    size,
                    align,
                } in &self.cleanup
                {
                    uwriteln!(
                        self.src,
                        "{qualifier}Memory.free(Address.fromInt({address}), {size}, {align});"
                    );
                }

                if self.needs_cleanup_list {
                    uwrite!(
                        self.src,
                        "
                        for ({qualifier}Cleanup cleanup : cleanupList) {{
                            {qualifier}Memory.free(Address.fromInt(cleanup.address), cleanup.size, cleanup.align);
                        }}
                        "
                    );
                }

                if !self.async_ret_areas.is_empty() {
                    if *amt == 1 {
                        uwriteln!(self.src, "var returnValue = {};", operands[0]);
                    }
                    for (area, size, align) in mem::take(&mut self.async_ret_areas) {
                        uwriteln!(self.src, "{qualifier}Memory.free({area}, {size}, {align});");
                    }
                    if *amt == 1 {
                        uwriteln!(self.src, "return returnValue;");
                    }
                } else {
                    match *amt {
                        0 => (),
                        1 => uwriteln!(self.src, "return {};", operands[0]),
                        count => {
                            let results = operands.join(", ");
                            uwriteln!(self.src, "return new {qualifier}Tuple{count}<>({results});",)
                        }
                    }
                }
            }

            Instruction::I32Load { offset }
            | Instruction::PointerLoad { offset }
            | Instruction::LengthLoad { offset } => results.push(format!(
                "Address.fromInt(({}) + {offset}).getInt()",
                operands[0],
                offset = offset.size_wasm32()
            )),

            Instruction::I32Load8U { offset } => results.push(format!(
                "(((int) Address.fromInt(({}) + {offset}).getByte()) & 0xFF)",
                operands[0],
                offset = offset.size_wasm32()
            )),

            Instruction::I32Load8S { offset } => results.push(format!(
                "((int) Address.fromInt(({}) + {offset}).getByte())",
                operands[0],
                offset = offset.size_wasm32()
            )),

            Instruction::I32Load16U { offset } => results.push(format!(
                "(((int) Address.fromInt(({}) + {offset}).getShort()) & 0xFFFF)",
                operands[0],
                offset = offset.size_wasm32()
            )),

            Instruction::I32Load16S { offset } => results.push(format!(
                "((int) Address.fromInt(({}) + {offset}).getShort())",
                operands[0],
                offset = offset.size_wasm32()
            )),

            Instruction::I64Load { offset } => results.push(format!(
                "Address.fromInt(({}) + {offset}).getLong()",
                operands[0],
                offset = offset.size_wasm32()
            )),

            Instruction::F32Load { offset } => results.push(format!(
                "Address.fromInt(({}) + {offset}).getFloat()",
                operands[0],
                offset = offset.size_wasm32()
            )),

            Instruction::F64Load { offset } => results.push(format!(
                "Address.fromInt(({}) + {offset}).getDouble()",
                operands[0],
                offset = offset.size_wasm32()
            )),

            Instruction::I32Store { offset }
            | Instruction::PointerStore { offset }
            | Instruction::LengthStore { offset } => uwriteln!(
                self.src,
                "Address.fromInt(({}) + {offset}).putInt({});",
                operands[1],
                operands[0],
                offset = offset.size_wasm32()
            ),

            Instruction::I32Store8 { offset } => uwriteln!(
                self.src,
                "Address.fromInt(({}) + {offset}).putByte((byte) ({}));",
                operands[1],
                operands[0],
                offset = offset.size_wasm32()
            ),

            Instruction::I32Store16 { offset } => uwriteln!(
                self.src,
                "Address.fromInt(({}) + {offset}).putShort((short) ({}));",
                operands[1],
                operands[0],
                offset = offset.size_wasm32()
            ),

            Instruction::I64Store { offset } => uwriteln!(
                self.src,
                "Address.fromInt(({}) + {offset}).putLong({});",
                operands[1],
                operands[0],
                offset = offset.size_wasm32()
            ),

            Instruction::F32Store { offset } => uwriteln!(
                self.src,
                "Address.fromInt(({}) + {offset}).putFloat({});",
                operands[1],
                operands[0],
                offset = offset.size_wasm32()
            ),

            Instruction::F64Store { offset } => uwriteln!(
                self.src,
                "Address.fromInt(({}) + {offset}).putDouble({});",
                operands[1],
                operands[0],
                offset = offset.size_wasm32()
            ),

            Instruction::Malloc { .. } => unimplemented!(),

            Instruction::GuestDeallocate { .. } if self.keep_memory => {}

            Instruction::GuestDeallocate { size, align } => {
                uwriteln!(
                    self.src,
                    "{qualifier}Memory.free(Address.fromInt({}), {size}, {align});",
                    operands[0],
                    size = size.size_wasm32(),
                    align = align.align_wasm32()
                )
            }

            Instruction::GuestDeallocateString if self.keep_memory => {}

            Instruction::GuestDeallocateString => uwriteln!(
                self.src,
                "{qualifier}Memory.free(Address.fromInt({}), {}, 1);",
                operands[0],
                operands[1]
            ),

            Instruction::GuestDeallocateVariant { blocks } => {
                let cases = self
                    .blocks
                    .drain(self.blocks.len() - blocks..)
                    .enumerate()
                    .map(|(i, Block { body, results, .. })| {
                        assert!(results.is_empty());

                        format!(
                            "case {i}: {{
                                 {body}
                                 break;
                             }}"
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n");

                let op = &operands[0];

                uwrite!(
                    self.src,
                    "
                    switch ({op}) {{
                        {cases}
                    }}
                    "
                );
            }

            Instruction::GuestDeallocateList { element } => {
                let Block {
                    body,
                    results,
                    base,
                    ..
                } = self.blocks.pop().unwrap();
                assert!(results.is_empty());

                let address = &operands[0];
                let length = &operands[1];

                let size = self.r#gen.r#gen.sizes.size(element).size_wasm32();
                let align = self.r#gen.r#gen.sizes.align(element).align_wasm32();

                if !body.trim().is_empty() {
                    let index = self.locals.tmp("index");

                    uwrite!(
                        self.src,
                        "
                        for (int {index} = 0; {index} < ({length}); ++{index}) {{
                            int {base} = ({address}) + ({index} * {size});
                            {body}
                        }}
                        "
                    );
                }

                if !self.keep_memory {
                    uwriteln!(
                        self.src,
                        "{qualifier}Memory.free(Address.fromInt({address}), ({length}) * {size}, {align});"
                    );
                }
            }

            Instruction::GuestDeallocateMap { key, value } => {
                let Block {
                    body,
                    results,
                    base,
                    ..
                } = self.blocks.pop().unwrap();
                assert!(results.is_empty());

                let address = &operands[0];
                let length = &operands[1];
                let entry = self
                    .r#gen
                    .r#gen
                    .sizes
                    .record([*key, *value].iter().copied());
                let size = entry.size.size_wasm32();
                let align = entry.align.align_wasm32();

                if !body.trim().is_empty() {
                    let index = self.locals.tmp("index");

                    uwrite!(
                        self.src,
                        "
                        for (int {index} = 0; {index} < ({length}); ++{index}) {{
                            int {base} = ({address}) + ({index} * {size});
                            {body}
                        }}
                        "
                    );
                }

                if !self.keep_memory {
                    uwriteln!(
                        self.src,
                        "{qualifier}Memory.free(Address.fromInt({address}), ({length}) * {size}, {align});"
                    );
                }
            }

            Instruction::Flush { amt } => {
                results.extend(operands.iter().take(*amt).cloned());
            }

            Instruction::FutureLower { .. } | Instruction::StreamLower { .. } => {
                results.push(format!("({}).takeHandle()", operands[0]))
            }

            Instruction::FutureLift { payload, .. } => {
                let vtable = self.r#gen.payload_vtable(true, payload.as_ref());
                let reader = format!("{}FutureReader", self.r#gen.r#gen.qualifier());
                results.push(format!(
                    "{reader}.fromHandle({vtable}.INSTANCE, {})",
                    operands[0]
                ))
            }

            Instruction::StreamLift { payload, .. } => {
                let vtable = self.r#gen.payload_vtable(false, payload.as_ref());
                let reader = format!("{}StreamReader", self.r#gen.r#gen.qualifier());
                results.push(format!(
                    "{reader}.fromHandle({vtable}.INSTANCE, {})",
                    operands[0]
                ))
            }

            Instruction::ErrorContextLower => {
                self.r#gen.r#gen.needs_error_context = true;
                results.push(format!("({}).takeHandle()", operands[0]))
            }

            Instruction::ErrorContextLift => {
                self.r#gen.r#gen.needs_error_context = true;
                results.push(format!(
                    "{}ErrorContext.fromHandle({})",
                    self.r#gen.r#gen.qualifier(),
                    operands[0]
                ))
            }

            Instruction::DropHandle { .. } => {
                uwriteln!(self.src, "({}).close();", operands[0]);
            }

            Instruction::AsyncTaskReturn { params, .. } => {
                if self.async_import {
                    // For imports this is the "return" of the blocking wrapper.
                    for Cleanup {
                        address,
                        size,
                        align,
                    } in &self.cleanup
                    {
                        uwriteln!(
                            self.src,
                            "{qualifier}Memory.free(Address.fromInt({address}), {size}, {align});"
                        );
                    }

                    if self.needs_cleanup_list {
                        uwrite!(
                            self.src,
                            "
                            for ({qualifier}Cleanup cleanup : cleanupList) {{
                                {qualifier}Memory.free(Address.fromInt(cleanup.address), cleanup.size, cleanup.align);
                            }}
                            "
                        );
                    }

                    if self.async_has_result {
                        uwriteln!(self.src, "return {};", operands[0]);
                    }
                } else {
                    let func_name = self.func_name.to_upper_camel_case();
                    let operands = operands.join(", ");
                    uwriteln!(self.src, "wasmTaskReturn{func_name}({operands});");

                    for Cleanup {
                        address,
                        size,
                        align,
                    } in &self.cleanup
                    {
                        uwriteln!(
                            self.src,
                            "{qualifier}Memory.free(Address.fromInt({address}), {size}, {align});"
                        );
                    }

                    if self.needs_cleanup_list {
                        uwrite!(
                            self.src,
                            "
                            for ({qualifier}Cleanup cleanup : cleanupList) {{
                                {qualifier}Memory.free(Address.fromInt(cleanup.address), cleanup.size, cleanup.align);
                            }}
                            "
                        );
                    }
                    self.task_return = Some(params.to_vec());
                }
            }
        }
    }

    fn return_pointer(&mut self, size: ArchitectureSize, align: Alignment) -> String {
        // Concurrent async calls can't share the static return area.
        if self.async_import {
            let area = self.locals.tmp("retArea");
            let (size, align) = (size.size_wasm32(), align.align_wasm32());
            uwriteln!(
                self.src,
                "Address {area} = {}Memory.malloc({size}, {align});",
                self.r#gen.r#gen.qualifier()
            );
            self.async_ret_areas.push((area.clone(), size, align));
            return format!("{area}.toInt()");
        }
        self.r#gen.r#gen.return_area_size = self.r#gen.r#gen.return_area_size.max(size);
        self.r#gen.r#gen.return_area_align = self.r#gen.r#gen.return_area_align.max(align);
        format!("{}RETURN_AREA", self.r#gen.r#gen.qualifier())
    }

    fn push_block(&mut self) {
        self.block_storage.push(BlockStorage {
            body: mem::take(&mut self.src),
            element: self.locals.tmp("element"),
            base: self.locals.tmp("base"),
            map_key: self.locals.tmp("mapKey"),
            map_value: self.locals.tmp("mapValue"),
            cleanup: mem::take(&mut self.cleanup),
        });
    }

    fn finish_block(&mut self, operands: &mut Vec<String>) {
        let BlockStorage {
            body,
            element,
            base,
            map_key,
            map_value,
            cleanup,
        } = self.block_storage.pop().unwrap();

        if !self.cleanup.is_empty() {
            self.needs_cleanup_list = true;

            for Cleanup {
                address,
                size,
                align,
            } in &self.cleanup
            {
                uwriteln!(
                    self.src,
                    "cleanupList.add(new {}Cleanup({address}, {size}, {align}));",
                    self.r#gen.r#gen.qualifier()
                );
            }
        }

        self.cleanup = cleanup;

        self.blocks.push(Block {
            body: mem::replace(&mut self.src, body),
            results: mem::take(operands),
            element,
            base,
            map_key,
            map_value,
        });
    }

    fn sizes(&self) -> &SizeAlign {
        &self.r#gen.r#gen.sizes
    }

    fn is_list_canonical(&self, _resolve: &Resolve, element: &Type) -> bool {
        is_primitive(element)
    }
}

fn perform_cast(op: &str, cast: &Bitcast) -> String {
    match cast {
        Bitcast::I32ToF32 => {
            format!("Float.intBitsToFloat({op})")
        }
        Bitcast::I64ToF32 => format!("Float.intBitsToFloat((int) ({op}))"),
        Bitcast::F32ToI32 => {
            format!("Float.floatToIntBits({op})")
        }
        Bitcast::F32ToI64 => format!("(long) Float.floatToIntBits({op})"),
        Bitcast::I64ToF64 => {
            format!("Double.longBitsToDouble({op})")
        }
        Bitcast::F64ToI64 => {
            format!("Double.doubleToLongBits({op})")
        }
        Bitcast::I32ToI64 => format!("(long) ({op})"),
        Bitcast::I64ToI32 => format!("(int) ({op})"),
        Bitcast::I64ToP64 => format!("{op}"),
        Bitcast::P64ToI64 => format!("{op}"),
        Bitcast::LToI64 | Bitcast::PToP64 => format!("(long) ({op})"),
        Bitcast::I64ToL | Bitcast::P64ToP => format!("(int) ({op})"),
        Bitcast::I32ToP
        | Bitcast::PToI32
        | Bitcast::I32ToL
        | Bitcast::LToI32
        | Bitcast::LToP
        | Bitcast::PToL
        | Bitcast::None => op.to_owned(),

        Bitcast::Sequence(sequence) => {
            let [first, second] = &**sequence;
            perform_cast(&perform_cast(op, first), second)
        }
    }
}

fn int_type(int: Int) -> &'static str {
    match int {
        Int::U8 => "byte",
        Int::U16 => "short",
        Int::U32 => "int",
        Int::U64 => "long",
    }
}

fn wasm_type(ty: WasmType) -> &'static str {
    match ty {
        WasmType::I32 => "int",
        WasmType::I64 => "long",
        WasmType::F32 => "float",
        WasmType::F64 => "double",
        WasmType::Pointer => "int",
        WasmType::PointerOrI64 => "long",
        WasmType::Length => "int",
    }
}

fn flags_repr(flags: &Flags) -> Int {
    match flags.repr() {
        FlagsRepr::U8 => Int::U8,
        FlagsRepr::U16 => Int::U16,
        FlagsRepr::U32(1) => Int::U32,
        FlagsRepr::U32(2) => Int::U64,
        repr => panic!("unimplemented flags {repr:?}"),
    }
}

fn list_element_info(ty: &Type) -> (usize, &'static str) {
    match ty {
        Type::U8 | Type::S8 => (1, "byte"),
        Type::U16 | Type::S16 => (2, "short"),
        Type::U32 | Type::S32 => (4, "int"),
        Type::U64 | Type::S64 => (8, "long"),
        Type::F32 => (4, "float"),
        Type::F64 => (8, "double"),
        _ => unreachable!(),
    }
}

fn indent(code: &str) -> String {
    let mut indented = String::with_capacity(code.len());
    let mut indent = 0;
    let mut was_empty = false;
    for line in code.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if was_empty {
                continue;
            }
            was_empty = true;
        } else {
            was_empty = false;
        }

        if trimmed.starts_with('}') {
            indent -= 1;
        }
        indented.extend(iter::repeat_n(' ', indent * 4));
        indented.push_str(trimmed);
        if trimmed.ends_with('{') {
            indent += 1;
        }
        indented.push('\n');
    }
    indented
}

// Accessors become `get-<prop>` / `set-<prop>` members.
fn member_name(func: &Function) -> String {
    match func.kind.accessor() {
        Some(wit_bindgen_core::wit_parser::AccessorKind::Getter) => {
            format!("get-{}", func.item_name())
        }
        Some(wit_bindgen_core::wit_parser::AccessorKind::Setter) => {
            format!("set-{}", func.item_name())
        }
        None => func.item_name().to_string(),
    }
}

const SPLIT: &str = "/*SPLIT*/";

fn resource_name(resolve: &Resolve, func: &Function) -> Option<String> {
    InterfaceGenerator::resource_of(func).map(|id| resolve.types[id].name.clone().unwrap())
}

fn is_primitive(ty: &Type) -> bool {
    matches!(
        ty,
        Type::U8
            | Type::S8
            | Type::U16
            | Type::S16
            | Type::U32
            | Type::S32
            | Type::U64
            | Type::S64
            | Type::F32
            | Type::F64
    )
}

fn sanitize_type(name: &str) -> String {
    let mut out = String::new();
    let mut token = String::new();
    for c in name.chars().chain(std::iter::once(' ')) {
        if c.is_alphanumeric() {
            token.push(c);
        } else {
            // Drop package qualifiers such as `java.util.`.
            if c != '.' && !token.is_empty() {
                let mut chars = token.chars();
                out.extend(chars.next().unwrap().to_uppercase());
                out.push_str(chars.as_str());
            }
            token.clear();
        }
    }
    out
}

fn world_name(resolve: &Resolve, world: WorldId) -> String {
    format!(
        "wit.worlds.{}",
        resolve.worlds[world].name.to_upper_camel_case()
    )
}

fn interface_name(resolve: &Resolve, name: &WorldKey, direction: Direction) -> String {
    let pkg = match name {
        WorldKey::Name(_) => None,
        WorldKey::Interface(id) => {
            let pkg = resolve.interfaces[*id].package.unwrap();
            Some(resolve.packages[pkg].name.clone())
        }
    };

    let name = match name {
        WorldKey::Name(name) => name,
        WorldKey::Interface(id) => resolve.interfaces[*id].name.as_ref().unwrap(),
    }
    .to_upper_camel_case();

    format!(
        "wit.{}.{}{name}",
        match direction {
            Direction::Import => "imports",
            Direction::Export => "exports",
        },
        if let Some(name) = &pkg {
            format!(
                "{}.{}.",
                name.namespace.to_java_ident(),
                name.name.to_java_ident()
            )
        } else {
            String::new()
        }
    )
}

fn split_qualified_name(name: &str) -> (String, &str) {
    let tokens = name.split('.').collect::<Vec<_>>();

    let package = tokens
        .iter()
        .copied()
        .take(tokens.len() - 1)
        .collect::<Vec<_>>()
        .join(".");

    let name = tokens.last().unwrap();

    (package, name)
}

trait ToJavaIdent: ToOwned {
    fn to_java_ident(&self) -> Self::Owned;
}

impl ToJavaIdent for str {
    fn to_java_ident(&self) -> String {
        // Escape Java keywords
        // Source: https://docs.oracle.com/javase/tutorial/java/nutsandbolts/_keywords.html
        match self {
            "abstract" | "continue" | "for" | "new" | "switch" | "assert" | "default" | "goto"
            | "package" | "synchronized" | "boolean" | "do" | "if" | "private" | "this"
            | "break" | "double" | "implements" | "protected" | "throw" | "byte" | "else"
            | "import" | "public" | "throws" | "case" | "enum" | "instanceof" | "return"
            | "transient" | "catch" | "extends" | "int" | "short" | "try" | "char" | "final"
            | "interface" | "static" | "void" | "class" | "finally" | "long" | "strictfp"
            | "volatile" | "const" | "float" | "native" | "super" | "while" => format!("{self}_"),
            _ => self.to_lower_camel_case(),
        }
    }
}
