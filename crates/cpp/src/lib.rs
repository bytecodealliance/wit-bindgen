use anyhow::{Result, bail};
use heck::{ToPascalCase, ToShoutySnakeCase, ToSnakeCase, ToUpperCamelCase};
use indexmap::{IndexMap, IndexSet};
use std::{
    collections::{HashMap, HashSet},
    fmt::{self, Display, Write as FmtWrite},
    io::{Read, Write},
    path::PathBuf,
    process::{Command, Stdio},
    str::FromStr,
};
use wit_bindgen_c::to_c_ident;
use wit_bindgen_core::{
    AsyncFilterSet, Files, InterfaceGenerator, Source, Types, WorldGenerator,
    abi::{self, AbiVariant, Bindgen, Bitcast, LiftLower, WasmSignature, WasmType},
    name_package_module,
    symbol_name::{make_external_component, make_external_symbol, symbol_extensions},
    symmetric, uwrite, uwriteln,
    wit_parser::{
        Alignment, ArchitectureSize, Docs, Function, FunctionKind, Handle, Int, InterfaceId, Param,
        Resolve, SizeAlign, Stability, Type, TypeDef, TypeDefKind, TypeId, TypeOwner, WorldId,
        WorldItem, WorldKey,
    },
};
use wit_parser::TypeIdVisitor;

pub const RESOURCE_IMPORT_BASE_CLASS_NAME: &str = "ResourceImportBase";
pub const RESOURCE_EXPORT_BASE_CLASS_NAME: &str = "ResourceExportBase";
pub const RESOURCE_TABLE_NAME: &str = "ResourceTable";
pub const OWNED_CLASS_NAME: &str = "Owned";
pub const POINTER_SIZE_EXPRESSION: &str = "sizeof(void*)";

type CppType = String;

#[derive(Clone, Copy, Debug)]
enum Flavor {
    Argument(AbiVariant),
    Result(AbiVariant),
    InStruct,
    BorrowedArgument,
}

#[derive(Default)]
struct HighlevelSignature {
    /// this is a constructor or destructor without a written type
    // implicit_result: bool, -> empty result
    const_member: bool,
    static_member: bool,
    result: CppType,
    arguments: Vec<(String, CppType)>,
    name: String,
    namespace: Vec<String>,
    implicit_self: bool,
    post_return: bool,
}

// follows https://google.github.io/styleguide/cppguide.html

#[derive(Default)]
struct Includes {
    needs_vector: bool,
    needs_expected: bool,
    needs_string: bool,
    needs_string_view: bool,
    needs_optional: bool,
    needs_cstring: bool,
    needs_imported_resources: bool,
    needs_exported_resources: bool,
    needs_variant: bool,
    needs_tuple: bool,
    needs_assert: bool,
    needs_bit: bool,
    needs_span: bool,
    // needs wit types
    needs_wit: bool,
    needs_memory: bool,
    needs_future: bool,
    needs_stream: bool,
    needs_array: bool,
}

impl Includes {
    fn merge(&mut self, other: &Includes) {
        self.needs_vector |= other.needs_vector;
        self.needs_expected |= other.needs_expected;
        self.needs_string |= other.needs_string;
        self.needs_string_view |= other.needs_string_view;
        self.needs_optional |= other.needs_optional;
        self.needs_cstring |= other.needs_cstring;
        self.needs_imported_resources |= other.needs_imported_resources;
        self.needs_exported_resources |= other.needs_exported_resources;
        self.needs_variant |= other.needs_variant;
        self.needs_tuple |= other.needs_tuple;
        self.needs_assert |= other.needs_assert;
        self.needs_bit |= other.needs_bit;
        self.needs_span |= other.needs_span;
        self.needs_wit |= other.needs_wit;
        self.needs_memory |= other.needs_memory;
        self.needs_future |= other.needs_future;
        self.needs_stream |= other.needs_stream;
        self.needs_array |= other.needs_array;
    }
}

#[derive(Default)]
struct SourceWithState {
    src: Source,
    namespace: Vec<String>,
}

#[derive(Eq, Hash, PartialEq, Clone, Copy, Debug)]
enum Direction {
    Import,
    Export,
}

#[derive(Default)]
struct Cpp {
    opts: Opts,
    c_src: SourceWithState,
    h_src: SourceWithState,
    c_src_head: Source,
    extern_c_decls: Source,
    vtable_decls: Source,
    future_vtables: HashSet<String>,
    stream_vtables: HashSet<String>,
    /// `--async-api future`: wit::StreamProperties<wit::Void> (for a stream
    /// without payload) has been emitted
    stream_unit_defined: bool,
    dependencies: Includes,
    includes: Vec<String>,
    exported_symbols: Vec<String>,
    world: String,
    world_id: Option<WorldId>,
    imported_interfaces: HashSet<InterfaceId>,
    instance_names: HashMap<InterfaceId, String>,
    user_class_files: HashMap<String, String>,
    user_class_includes: Vec<String>,
    defined_types: HashSet<(Vec<String>, String)>,
    types: Types,

    // needed for symmetric disambiguation
    interface_prefixes: HashMap<(Direction, WorldKey), String>,
    import_prefix: Option<String>,

    temp: usize,
}

#[cfg(feature = "clap")]
fn parse_with(s: &str) -> Result<(String, String), String> {
    let (k, v) = s.split_once('=').ok_or_else(|| {
        format!("expected string of form `<key>=<value>[,<key>=<value>...]`; got `{s}`")
    })?;
    Ok((k.to_string(), v.to_string()))
}

#[derive(Default, Debug, Clone)]
#[cfg_attr(feature = "clap", derive(clap::Args))]
pub struct Opts {
    /// Call clang-format on the generated code
    #[cfg_attr(feature = "clap", arg(long, default_value_t = bool::default()))]
    pub format: bool,
    /// 64bit guest
    #[cfg_attr(feature = "clap", arg(long, default_value_t = bool::default()))]
    pub wasm64: bool,

    /// Place each interface in its own file,
    /// this enables sharing bindings across projects
    #[cfg_attr(feature = "clap", arg(long, default_value_t = bool::default()))]
    pub split_interfaces: bool,

    /// Optionally prefix any export names with the specified value.
    ///
    /// This is useful to avoid name conflicts when testing.
    #[cfg_attr(feature = "clap", arg(long))]
    pub export_prefix: Option<String>,

    /// Wrap all C++ classes inside a custom namespace.
    ///
    /// This avoids identical names across components, useful for native
    #[cfg_attr(feature = "clap", arg(long))]
    pub internal_prefix: Option<String>,

    /// Symmetric ABI, this enables to directly link components to each
    /// other and removes the primary distinction between host and guest.
    #[cfg_attr(feature = "clap", arg(long, default_value_t = bool::default()))]
    pub symmetric: bool,

    /// Set API style to symmetric or asymmetric
    ///
    /// Symmetric API is the same API for imported and exported functions.
    /// Reduces the allocation overhead for symmetric ABI.
    #[cfg_attr(
        feature = "clap",
        arg(
            long,
            default_value_t = APIStyle::default(),
            value_name = "STYLE",
        ),
    )]
    pub api_style: APIStyle,

    /// How async functions, futures and streams are exposed to the user with
    /// `--symmetric`
    ///
    /// `coroutine` (the default) maps them to `wit::Task`, `wit::FutureReader`
    /// and `StreamReader` (C++20 coroutines), identical to the canonical ABI
    /// mode. `future` maps async functions and WIT futures to `std::future`
    /// and streams to a callback based stream, using threads instead of
    /// coroutines. The generated code compiles as C++17 (it needs a
    /// `std::expected` compatible type for `result`, like the tl::expected
    /// shim of the test headers). `future` requires `--symmetric` as there are
    /// no threads in a component.
    #[cfg_attr(
        feature = "clap",
        arg(
            long,
            default_value_t = AsyncApi::default(),
            value_name = "API",
        ),
    )]
    pub async_api: AsyncApi,

    /// Whether to generate owning or borrowing type definitions for `record` arguments to imported functions.
    ///
    /// Valid values include:
    ///
    /// - `owning`: Generated types will be composed entirely of owning fields,
    ///   regardless of whether they are used as parameters to imports or not.
    ///
    /// - `coarse-borrowing`: Generated types used as parameters to imports will be
    ///   "deeply borrowing", i.e. contain references rather than owned values,
    ///   so long as they don't contain resources, in which case they will be
    ///   owning.
    ///
    /// - `fine-borrowing": Generated types used as parameters to imports will be
    ///   "deeply borrowing", i.e. contain references rather than owned values
    ///   for all fields that are not resources, which will be owning.
    #[cfg_attr(feature = "clap", arg(long, default_value_t = Ownership::Owning))]
    pub ownership: Ownership,

    /// Where to place output files
    #[cfg_attr(feature = "clap", arg(skip))]
    out_dir: Option<PathBuf>,

    /// Importing wit interface from custom include
    ///
    /// Argument must be of the form `k=v` and this option can be passed
    /// multiple times or one option can be comma separated, for example
    /// `k1=v1,k2=v2`.
    #[cfg_attr(feature = "clap", arg(long, value_parser = parse_with, value_delimiter = ','))]
    pub with: Vec<(String, String)>,

    /// Functions that are not using async will be using synchronous calls
    #[cfg_attr(feature = "clap", clap(flatten))]
    pub async_: AsyncFilterSet,
}

/// How futures and streams are mapped to C++ in symmetric mode.
#[derive(Default, Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum AsyncApi {
    /// `wit::FutureReader`/`wit::StreamReader` using C++20 coroutines
    #[default]
    Coroutine,
    /// `std::future` and threads (C++17 compatible)
    Future,
}

impl Display for AsyncApi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AsyncApi::Coroutine => write!(f, "coroutine"),
            AsyncApi::Future => write!(f, "future"),
        }
    }
}

impl FromStr for AsyncApi {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "coroutine" => Ok(AsyncApi::Coroutine),
            "future" => Ok(AsyncApi::Future),
            _ => bail!("unrecognized async API: `{s}`; expected `coroutine` or `future`"),
        }
    }
}

impl Opts {
    /// Symmetric mode with the `std::future` based async functions, futures
    /// and streams (C++17, threads instead of coroutines)
    fn std_future_api(&self) -> bool {
        self.symmetric && self.async_api == AsyncApi::Future
    }

    /// The type of a view on contiguous elements
    fn span_type(&self) -> &'static str {
        if self.std_future_api() {
            "wit::span"
        } else {
            "std::span"
        }
    }

    /// The (move only) handle of a result which becomes available later
    fn future_type(&self) -> &'static str {
        "std::future"
    }

    /// The function reinterpreting the bits of a number
    fn bit_cast_fn(&self) -> &'static str {
        if self.std_future_api() {
            "wit::bit_cast"
        } else {
            "std::bit_cast"
        }
    }
}

/// Supported API styles for the generated bindings.
#[derive(Default, Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum APIStyle {
    /// Imported functions borrow arguments, while exported functions receive owned arguments. Reduces the allocation overhead for the canonical ABI.
    #[default]
    Asymmetric,
    /// Same API for imported and exported functions. Reduces the allocation overhead for symmetric ABI.
    Symmetric,
}

impl Display for APIStyle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            APIStyle::Asymmetric => write!(f, "asymmetric"),
            APIStyle::Symmetric => write!(f, "symmetric"),
        }
    }
}

impl FromStr for APIStyle {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "asymmetric" => Ok(APIStyle::Asymmetric),
            "symmetric" => Ok(APIStyle::Symmetric),
            _ => bail!("unrecognized API style: `{s}`; expected `asymmetric` or `symmetric`"),
        }
    }
}

#[derive(Default, Debug, Clone, Copy)]
pub enum Ownership {
    /// Generated types will be composed entirely of owning fields, regardless
    /// of whether they are used as parameters to imports or not.
    #[default]
    Owning,

    /// Generated types used as parameters to imports will be "deeply
    /// borrowing", i.e. contain references rather than owned values when
    /// applicable.
    CoarseBorrowing,

    /// Generated types used as parameters to imports will be "deeply
    /// borrowing", i.e. contain references rather than owned values
    /// for all fields that are not resources, which will be owning.
    FineBorrowing,
}

impl FromStr for Ownership {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "owning" => Ok(Self::Owning),
            "coarse-borrowing" => Ok(Self::CoarseBorrowing),
            "fine-borrowing" => Ok(Self::FineBorrowing),
            _ => Err(format!(
                "unrecognized ownership: `{s}`; \
                 expected `owning`, `coarse-borrowing`, or `fine-borrowing`"
            )),
        }
    }
}

impl fmt::Display for Ownership {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Ownership::Owning => "owning",
            Ownership::CoarseBorrowing => "coarse-borrowing",
            Ownership::FineBorrowing => "fine-borrowing",
        })
    }
}

impl Opts {
    pub fn build(mut self, out_dir: Option<&PathBuf>) -> Box<dyn WorldGenerator> {
        let mut r = Cpp::new();
        self.out_dir = out_dir.cloned();
        r.opts = self;
        Box::new(r)
    }

    fn is_only_handle(&self, variant: AbiVariant) -> bool {
        !matches!(variant, AbiVariant::GuestExport)
    }

    fn ptr_type(&self) -> &'static str {
        "uint8_t*"
    }

    // we need to map pointers depending on context
    fn wasm_type(&self, ty: WasmType) -> &'static str {
        match ty {
            WasmType::Pointer => self.ptr_type(),
            _ => wit_bindgen_c::wasm_type(ty),
        }
    }
}

impl Cpp {
    fn new() -> Cpp {
        Cpp::default()
    }

    fn update_instance_name(&mut self, resolve: &Resolve, name: &WorldKey, id: InterfaceId) {
        match name {
            WorldKey::Name(instance) if resolve.interfaces[id].name.is_some() => {
                self.instance_names.insert(id, instance.clone());
            }
            _ => {
                self.instance_names.remove(&id);
            }
        }
    }

    pub fn is_first_definition(&mut self, ns: &Vec<String>, name: &str) -> bool {
        let owned = (ns.to_owned(), name.to_owned());
        if !self.defined_types.contains(&owned) {
            self.defined_types.insert(owned);
            true
        } else {
            false
        }
    }

    fn include(&mut self, s: &str) {
        self.includes.push(s.to_string());
    }

    /// Returns true if the function is a fallible constructor.
    ///
    /// Fallible constructors are constructors that return `result<T, E>` instead of just `T`.
    /// In the generated C++ code, these become static factory methods named `Create` that
    /// return `std::expected<T, E>`, rather than regular constructors.
    fn is_fallible_constructor(&self, resolve: &Resolve, func: &Function) -> bool {
        matches!(&func.kind, FunctionKind::Constructor(_))
            && func.result.as_ref().is_some_and(|ty| {
                if let Type::Id(id) = ty {
                    matches!(&resolve.types[*id].kind, TypeDefKind::Result(_))
                } else {
                    false
                }
            })
    }

    pub fn is_async(
        &mut self,
        resolve: &Resolve,
        interface: Option<&WorldKey>,
        func: &Function,
        is_import: bool,
    ) -> bool {
        matches!(
            func.kind,
            FunctionKind::AsyncFreestanding
                | FunctionKind::AsyncMethod(_)
                | FunctionKind::AsyncStatic(_)
        ) || self
            .opts
            .async_
            .is_async(resolve, interface, func, is_import)
    }

    fn interface<'a>(
        &'a mut self,
        resolve: &'a Resolve,
        name: Option<&'a WorldKey>,
        in_guest_import: bool,
        wasm_import_module: Option<String>,
    ) -> Result<CppInterfaceGenerator<'a>> {
        let mut sizes = if self.opts.symmetric {
            SizeAlign::new_symmetric()
        } else {
            SizeAlign::default()
        };
        sizes.fill(resolve, self.world_id.unwrap())?;

        Ok(CppInterfaceGenerator {
            _src: Source::default(),
            r#gen: self,
            resolve,
            interface: None,
            _name: name,
            sizes,
            in_guest_import,
            wasm_import_module,
            lift_lower_defined: Default::default(),
        })
    }

    fn clang_format(code: &mut String) {
        let mut child = Command::new("clang-format")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("failed to spawn `clang-format`");
        child
            .stdin
            .take()
            .unwrap()
            .write_all(code.as_bytes())
            .unwrap();
        code.truncate(0);
        child.stdout.take().unwrap().read_to_string(code).unwrap();
        let status = child.wait().unwrap();
        assert!(status.success());
    }

    fn perform_cast(&mut self, op: &str, cast: &Bitcast) -> String {
        match cast {
            Bitcast::I32ToF32 | Bitcast::I64ToF32 => {
                self.dependencies.needs_bit = true;
                format!("{}<float, int32_t>({op})", self.opts.bit_cast_fn())
            }
            Bitcast::F32ToI32 | Bitcast::F32ToI64 => {
                self.dependencies.needs_bit = true;
                format!("{}<int32_t, float>({op})", self.opts.bit_cast_fn())
            }
            Bitcast::I64ToF64 => {
                self.dependencies.needs_bit = true;
                format!("{}<double, int64_t>({op})", self.opts.bit_cast_fn())
            }
            Bitcast::F64ToI64 => {
                self.dependencies.needs_bit = true;
                format!("{}<int64_t, double>({op})", self.opts.bit_cast_fn())
            }
            Bitcast::I32ToI64 | Bitcast::LToI64 => {
                format!("static_cast<int64_t>({op})")
            }
            Bitcast::PToP64 => {
                format!("static_cast<int64_t>(reinterpret_cast<uintptr_t>({op}))")
            }
            Bitcast::I64ToI32 | Bitcast::LToI32 => {
                format!("static_cast<int32_t>({op})")
            }
            Bitcast::PToI32 => {
                format!("static_cast<int32_t>(reinterpret_cast<uintptr_t>({op}))")
            }
            Bitcast::P64ToI64 | Bitcast::None | Bitcast::I64ToP64 => op.to_string(),
            Bitcast::P64ToP | Bitcast::I32ToP | Bitcast::LToP => {
                format!("reinterpret_cast<uint8_t*>({op})")
            }
            Bitcast::PToL => {
                format!("reinterpret_cast<size_t>({op})")
            }
            Bitcast::I32ToL | Bitcast::I64ToL => {
                format!("static_cast<size_t>({op})")
            }
            Bitcast::Sequence(sequence) => {
                let [first, second] = &**sequence;
                let inner = self.perform_cast(op, first);
                self.perform_cast(&inner, second)
            }
        }
    }

    fn finish_includes(&mut self) {
        if self.opts.std_future_api() {
            // wit::span and wit::bit_cast replace the C++20 library
            self.dependencies.needs_wit |=
                self.dependencies.needs_span || self.dependencies.needs_bit;
            self.dependencies.needs_span = false;
        }
        self.include("<cstdint>");
        self.include("<utility>"); // for std::move
        if self.dependencies.needs_string {
            self.include("<string>");
        }
        if self.dependencies.needs_string_view {
            self.include("<string_view>");
        }
        if self.dependencies.needs_vector {
            self.include("<vector>");
        }
        if self.dependencies.needs_expected {
            self.include("<expected>");
        }
        if self.dependencies.needs_future {
            self.include("<future>");
        }
        if self.dependencies.needs_stream {
            self.include("<stream_support.h>");
        }
        if self.dependencies.needs_optional || self.dependencies.needs_expected {
            self.include("<optional>");
        }
        if self.dependencies.needs_cstring {
            self.include("<cstring>");
        }
        if self.dependencies.needs_imported_resources {
            self.include("<cassert>");
        }
        if self.dependencies.needs_exported_resources {
            self.include("<map>");
        }
        if self.dependencies.needs_variant {
            self.include("<variant>");
        }
        if self.dependencies.needs_tuple {
            self.include("<tuple>");
        }
        if self.dependencies.needs_span {
            self.include("<span>");
        }
        if self.dependencies.needs_wit {
            self.include("\"wit.h\"");
        }
        if self.dependencies.needs_memory {
            self.include("<memory>");
        }
        if self.dependencies.needs_array {
            self.include("<array>");
        }
        if self.dependencies.needs_bit && !self.opts.std_future_api() {
            self.include("<bit>");
        }
    }

    fn start_new_file(&mut self, condition: Option<bool>) -> FileContext {
        if condition == Some(true) || self.opts.split_interfaces {
            FileContext {
                includes: std::mem::take(&mut self.includes),
                src: std::mem::take(&mut self.h_src),
                dependencies: std::mem::take(&mut self.dependencies),
                user_class_includes: std::mem::take(&mut self.user_class_includes),
            }
        } else {
            Default::default()
        }
    }

    fn finish_file(&mut self, namespace: &[String], store: FileContext) {
        if !store.src.src.is_empty() {
            let mut header = String::default();
            self.finish_includes();
            self.h_src.change_namespace(&[]);
            uwriteln!(header, "#pragma once");
            if self.opts.symmetric {
                uwriteln!(header, "#define WIT_SYMMETRIC");
            }
            for include in self.includes.iter() {
                uwriteln!(header, "#include {include}");
            }
            header.push_str(&self.h_src.src);
            for include in self.user_class_includes.iter() {
                uwriteln!(header, "#include {include}");
            }
            let mut filename = namespace.join("-");
            filename.push_str(".h");
            if self.opts.format {
                Self::clang_format(&mut header);
            }
            self.user_class_files.insert(filename.clone(), header);

            let _ = std::mem::replace(&mut self.includes, store.includes);
            let _ = std::mem::replace(&mut self.h_src, store.src);
            let file_deps = std::mem::replace(&mut self.dependencies, store.dependencies);
            self.dependencies.merge(&file_deps);
            let _ = std::mem::replace(&mut self.user_class_includes, store.user_class_includes);
            let inc = String::from("\"") + &filename + "\"";
            if !self.user_class_includes.contains(&inc) {
                self.user_class_includes.push(inc);
            }
        }
    }

    fn tmp(&mut self) -> usize {
        self.temp += 1;
        self.temp
    }
}

#[derive(Default)]
struct FileContext {
    includes: Vec<String>,
    src: SourceWithState,
    dependencies: Includes,
    user_class_includes: Vec<String>,
}

impl WorldGenerator for Cpp {
    fn preprocess(&mut self, resolve: &Resolve, world: WorldId) -> anyhow::Result<()> {
        if !self.opts.symmetric && self.opts.async_api == AsyncApi::Future {
            bail!(
                "`--async-api future` requires `--symmetric`: it is based on threads, \
                 which don't exist in components (use the default `--async-api coroutine`)"
            );
        }
        let name = &resolve.worlds[world].name;
        self.world = name.to_string();
        self.types.analyze(resolve);
        self.world_id = Some(world);
        for (name, item) in &resolve.worlds[world].exports {
            if let WorldItem::Interface { id, .. } = item {
                self.update_instance_name(resolve, name, *id);
            }
        }
        for (_name, item) in &resolve.worlds[world].exports {
            if let WorldItem::Interface { id, .. } = item {
                let namespc = namespace(resolve, &TypeOwner::Interface(*id), true, self);
                for &type_id in resolve.interfaces[*id].types.values() {
                    let ty = &resolve.types[type_id];
                    if matches!(ty.kind, TypeDefKind::Resource) {
                        if let Some(name) = &ty.name {
                            let pascal = name.to_upper_camel_case();
                            self.h_src.change_namespace(&namespc);
                            uwriteln!(self.h_src.src, "class {pascal};");
                        }
                    }
                }
            }
        }
        self.h_src.change_namespace(&Vec::default());
        //        self.sizes.fill(resolve);
        let export_name = if self.opts.symmetric {
            ""
        } else {
            ", __export_name__(\"cabi_realloc\")"
        };
        uwriteln!(
            self.c_src_head,
            r#"#include "{}_cpp.h"
            #include <cstdlib> // realloc

            extern "C" void *cabi_realloc(void *ptr, size_t old_size, size_t align, size_t new_size);

            __attribute__((__weak__{export_name}))
            void *cabi_realloc(void *ptr, size_t old_size, size_t align, size_t new_size) {{
                (void) old_size;
                void *ret = reinterpret_cast<void*>(align);
                if (new_size != 0) {{
                    ret = realloc(ptr, new_size);
                    if (!ret) {{ abort(); }}
                }}
                return ret;
            }}

            "#,
            self.world.to_snake_case(),
        );
        Ok(())
    }

    fn import_interface(
        &mut self,
        resolve: &Resolve,
        name: &WorldKey,
        id: InterfaceId,
        _files: &mut Files,
    ) -> anyhow::Result<()> {
        self.imported_interfaces.insert(id);
        self.update_instance_name(resolve, name, id);

        let full_name = resolve.name_world_key(name);
        match self.opts.with.iter().find(|e| e.0 == full_name) {
            None => {
                if let Some(prefix) = self
                    .interface_prefixes
                    .get(&(Direction::Import, name.clone()))
                {
                    self.import_prefix = Some(prefix.clone());
                }

                let store = self.start_new_file(None);
                let wasm_import_module = resolve.name_world_key(name);
                let binding = Some(name);
                let mut r#gen = self.interface(resolve, binding, true, Some(wasm_import_module))?;
                r#gen.interface = Some(id);
                let namespace = namespace(resolve, &TypeOwner::Interface(id), false, &*r#gen.r#gen);
                let docs = resolve.interfaces[id].docs.contents.as_deref();
                r#gen
                    .r#gen
                    .h_src
                    .change_namespace_with_docs(&namespace, docs);
                r#gen.types(id);

                for (_name, func) in resolve.interfaces[id].functions.iter() {
                    if matches!(
                        func.kind,
                        FunctionKind::Freestanding
                            | FunctionKind::Getter
                            | FunctionKind::Setter
                            | FunctionKind::AsyncFreestanding
                    ) {
                        let variant = if r#gen.is_async(func) {
                            AbiVariant::GuestImportAsync
                        } else {
                            AbiVariant::GuestImport
                        };
                        r#gen.r#gen.h_src.change_namespace(&namespace);
                        r#gen.generate_function(func, &TypeOwner::Interface(id), variant);
                    }
                }
                self.finish_file(&namespace, store);
            }
            Some((_, val)) => {
                let with_quotes = format!("\"{val}\"");
                if !self.includes.contains(&with_quotes) {
                    self.includes.push(with_quotes);
                }
            }
        }
        let _ = self.import_prefix.take();
        Ok(())
    }

    fn export_interface(
        &mut self,
        resolve: &Resolve,
        name: &WorldKey,
        id: InterfaceId,
        _files: &mut Files,
    ) -> anyhow::Result<()> {
        let old_prefix = self.opts.export_prefix.clone();
        if let Some(prefix) = self
            .interface_prefixes
            .get(&(Direction::Export, name.clone()))
        {
            self.opts.export_prefix =
                Some(prefix.clone() + old_prefix.as_ref().unwrap_or(&String::new()));
        }
        let store = self.start_new_file(None);
        self.h_src
            .src
            .push_str(&format!("// export_interface {name:?}\n"));
        self.imported_interfaces.remove(&id);
        self.update_instance_name(resolve, name, id);
        let wasm_import_module = resolve.name_world_key(name);
        let binding = Some(name);
        let mut r#gen = self.interface(resolve, binding, false, Some(wasm_import_module))?;
        r#gen.interface = Some(id);
        let namespace = namespace(resolve, &TypeOwner::Interface(id), true, &*r#gen.r#gen);
        let docs = resolve.interfaces[id].docs.contents.as_deref();
        r#gen
            .r#gen
            .h_src
            .change_namespace_with_docs(&namespace, docs);
        r#gen.types(id);

        for (_name, func) in resolve.interfaces[id].functions.iter() {
            if matches!(
                func.kind,
                FunctionKind::Freestanding
                    | FunctionKind::Getter
                    | FunctionKind::Setter
                    | FunctionKind::AsyncFreestanding
            ) {
                let variant = if r#gen.is_async(func) {
                    AbiVariant::GuestExportAsync
                } else {
                    AbiVariant::GuestExport
                };
                r#gen.r#gen.h_src.change_namespace(&namespace);
                r#gen.generate_function(func, &TypeOwner::Interface(id), variant);
            }
        }
        self.finish_file(&namespace, store);
        self.opts.export_prefix = old_prefix;
        Ok(())
    }

    fn import_funcs(
        &mut self,
        resolve: &Resolve,
        world: WorldId,
        funcs: &[(&str, &Function)],
        _files: &mut Files,
    ) -> Result<()> {
        let name = WorldKey::Name("$root".to_string()); //WorldKey::Name(resolve.worlds[world].name.clone());
        let wasm_import_module = resolve.name_world_key(&name);
        let binding = Some(name);
        let mut r#gen =
            self.interface(resolve, binding.as_ref(), true, Some(wasm_import_module))?;
        let namespace = namespace(resolve, &TypeOwner::World(world), false, &*r#gen.r#gen);

        for (_name, func) in funcs.iter() {
            if matches!(
                func.kind,
                FunctionKind::Freestanding
                    | FunctionKind::Getter
                    | FunctionKind::Setter
                    | FunctionKind::AsyncFreestanding
            ) {
                let variant = if r#gen.is_async(func) {
                    AbiVariant::GuestImportAsync
                } else {
                    AbiVariant::GuestImport
                };
                r#gen.r#gen.h_src.change_namespace(&namespace);
                r#gen.generate_function(func, &TypeOwner::World(world), variant);
            }
        }
        Ok(())
    }

    fn export_funcs(
        &mut self,
        resolve: &Resolve,
        world: WorldId,
        funcs: &[(&str, &Function)],
        _files: &mut Files,
    ) -> anyhow::Result<()> {
        let name = WorldKey::Name(resolve.worlds[world].name.clone());
        let binding = Some(name);
        let mut r#gen = self.interface(resolve, binding.as_ref(), false, None)?;
        let namespace = namespace(resolve, &TypeOwner::World(world), true, &*r#gen.r#gen);

        for (_name, func) in funcs.iter() {
            if matches!(
                func.kind,
                FunctionKind::Freestanding
                    | FunctionKind::Getter
                    | FunctionKind::Setter
                    | FunctionKind::AsyncFreestanding
            ) {
                let variant = if r#gen.is_async(func) {
                    AbiVariant::GuestExportAsync
                } else {
                    AbiVariant::GuestExport
                };
                r#gen.r#gen.h_src.change_namespace(&namespace);
                r#gen.generate_function(func, &TypeOwner::World(world), variant);
            }
        }
        Ok(())
    }

    fn import_types(
        &mut self,
        resolve: &Resolve,
        _world: WorldId,
        types: &[(&str, TypeId)],
        _files: &mut Files,
    ) -> Result<()> {
        let mut r#gen = self.interface(resolve, None, true, Some("$root".to_string()))?;
        for (name, id) in types.iter() {
            r#gen.define_type(name, *id);
        }
        Ok(())
    }

    fn finish(
        &mut self,
        resolve: &Resolve,
        world_id: WorldId,
        files: &mut Files,
    ) -> std::result::Result<(), anyhow::Error> {
        self.opts.async_.ensure_all_used()?;
        let world = &resolve.worlds[world_id];
        let snake = world.name.to_snake_case();
        let linking_symbol = wit_bindgen_c::component_type_object::linking_symbol(&world.name);

        let mut h_str = SourceWithState::default();
        let mut c_str = SourceWithState::default();

        let version = env!("CARGO_PKG_VERSION");
        uwriteln!(
            h_str.src,
            "// Generated by `wit-bindgen` {version}. DO NOT EDIT!"
        );

        uwrite!(
            h_str.src,
            "#ifndef __CPP_GUEST_BINDINGS_{0}_H
                #define __CPP_GUEST_BINDINGS_{0}_H\n",
            world.name.to_shouty_snake_case(),
        );
        if self.dependencies.needs_future || self.dependencies.needs_stream {
            if self.opts.std_future_api() {
                // async_support.h includes a wit.h next to it unless this one
                // has been seen (the blank line keeps clang-format from
                // sorting the includes)
                self.dependencies.needs_wit = true;
                uwriteln!(self.c_src_head, "#include \"wit.h\"\n");
            }
            uwriteln!(self.c_src_head, "#include \"async_support.h\"")
        }
        self.finish_includes();

        if self.opts.symmetric {
            uwriteln!(h_str.src, "#define WIT_SYMMETRIC");
        }
        for include in self.includes.iter() {
            uwriteln!(h_str.src, "#include {include}");
        }

        uwriteln!(
            c_str.src,
            "// Generated by `wit-bindgen` {version}. DO NOT EDIT!"
        );
        uwriteln!(
            c_str.src,
            "\n// Ensure that the *_component_type.o object is linked in"
        );
        uwrite!(
            c_str.src,
            "#ifdef __wasm32__
                   extern \"C\" void {linking_symbol}(void);
                   __attribute__((used))
                   void {linking_symbol}_public_use_in_this_compilation_unit(void) {{
                       {linking_symbol}();
                   }}
                   #endif
               ",
        );
        if self.dependencies.needs_assert {
            uwriteln!(c_str.src, "#include <assert.h>");
        }
        if self.dependencies.needs_span {
            uwriteln!(c_str.src, "#include <span>");
        }

        h_str.change_namespace(&Vec::default());

        self.c_src.change_namespace(&Vec::default());
        c_str.src.push_str(&self.c_src_head);
        c_str.src.push_str(&self.extern_c_decls);
        c_str.src.push_str(&self.vtable_decls);
        c_str.src.push_str(&self.c_src.src);
        self.h_src.change_namespace(&Vec::default());
        h_str.src.push_str(&self.h_src.src);

        for include in self.user_class_includes.iter() {
            uwriteln!(h_str.src, "#include {include}");
        }

        uwriteln!(c_str.src, "\n// Component Adapters");

        uwriteln!(
            h_str.src,
            "
            #endif"
        );

        if self.opts.format {
            Self::clang_format(c_str.src.as_mut_string());
            Self::clang_format(h_str.src.as_mut_string());
        }

        files.push(&format!("{snake}.cpp"), c_str.src.as_bytes());
        files.push(&format!("{snake}_cpp.h"), h_str.src.as_bytes());
        for (name, content) in self.user_class_files.iter() {
            // if the user class file exists create an updated .template
            let dst = match &self.opts.out_dir {
                Some(path) => path.join(name),
                None => name.into(),
            };
            if std::path::Path::exists(&dst) {
                files.push(&(String::from(name) + ".template"), content.as_bytes());
            } else {
                files.push(name, content.as_bytes());
            }
        }
        files.push(
            &format!("{snake}_component_type.o",),
            wit_bindgen_c::component_type_object::object(
                resolve,
                world_id,
                &world.name,
                wit_component::StringEncoding::UTF8,
                None,
            )
            .unwrap()
            .as_slice(),
        );
        if self.opts.symmetric {
            // this keeps the symbols down for shared objects, could be more specific
            let mut verscr = String::from("{\n  global:\n    *X00*;\n");
            for i in self.exported_symbols.iter() {
                verscr.push_str(&format!("    {i};\n"));
            }
            verscr.push_str("  local: *;\n};\n");
            files.push(&format!("{}.verscr", world.name), verscr.as_bytes());
        }

        if self.dependencies.needs_wit {
            files.push("wit.h", include_bytes!("../helper-types/wit.h"));
        }
        Ok(())
    }

    fn apply_resolve_options(&mut self, resolve: &mut Resolve, world: &mut WorldId) {
        if self.opts.symmetric {
            let world = &resolve.worlds[*world];
            let exports: HashMap<&WorldKey, &wit_bindgen_core::wit_parser::WorldItem> =
                world.exports.iter().collect();
            for (key, _item) in world.imports.iter() {
                // duplicate found
                if exports.contains_key(key)
                    && !self
                        .interface_prefixes
                        .contains_key(&(Direction::Import, key.clone()))
                    && !self
                        .interface_prefixes
                        .contains_key(&(Direction::Export, key.clone()))
                {
                    self.interface_prefixes
                        .insert((Direction::Import, key.clone()), "imp_".into());
                    self.interface_prefixes
                        .insert((Direction::Export, key.clone()), "exp_".into());
                }
            }
        }
    }
}

// determine namespace (for the lifted C++ function)
fn namespace(resolve: &Resolve, owner: &TypeOwner, guest_export: bool, r#gen: &Cpp) -> Vec<String> {
    let mut result = Vec::default();
    if let Some(prefix) = &r#gen.opts.internal_prefix {
        result.push(prefix.clone());
    }
    if guest_export {
        result.push(String::from("exports"));
    }
    match owner {
        TypeOwner::World(w) => result.push(to_c_ident(&resolve.worlds[*w].name)),
        TypeOwner::Interface(i) => {
            if let Some(instance) = r#gen.instance_names.get(i) {
                result.push(to_c_ident(instance));
            } else {
                let iface = &resolve.interfaces[*i];
                let pkg_id = iface.package.unwrap();
                let pkg = &resolve.packages[pkg_id];
                result.push(to_c_ident(&pkg.name.namespace));
                // Use name_package_module to get version-specific package names
                result.push(to_c_ident(&name_package_module(resolve, pkg_id)));
                if let Some(name) = &iface.name {
                    result.push(to_c_ident(name));
                }
            }
        }
        TypeOwner::None => (),
    }
    result
}

impl SourceWithState {
    fn change_namespace(&mut self, target: &[String]) {
        self.change_namespace_with_docs(target, None);
    }

    fn change_namespace_with_docs(&mut self, target: &[String], docs: Option<&str>) {
        let mut same = 0;
        // itertools::fold_while?
        for (a, b) in self.namespace.iter().zip(target.iter()) {
            if a == b {
                same += 1;
            } else {
                break;
            }
        }
        for _i in same..self.namespace.len() {
            uwrite!(self.src, "}}\n");
        }
        self.namespace.truncate(same);
        let new_namespaces: Vec<_> = target.iter().skip(same).collect();
        if !new_namespaces.is_empty() {
            if let Some(content) = docs {
                for line in content.trim().lines() {
                    uwriteln!(self.src, "/// {}", line);
                }
            }
            for i in &new_namespaces {
                uwrite!(self.src, "namespace {} {{\n", i);
                self.namespace.push(i.to_string());
            }
        }
    }

    fn qualify(&mut self, target: &[String]) {
        let mut same = 0;
        // itertools::fold_while?
        for (a, b) in self.namespace.iter().zip(target.iter()) {
            if a == b {
                same += 1;
            } else {
                break;
            }
        }
        if same == 0 && !target.is_empty() {
            // if the root namespace exists below the current namespace we need to start at root
            // Also ensure absolute qualification when crossing from exports to imports
            if self.namespace.contains(target.first().unwrap())
                || (self.namespace.first().map(|s| s.as_str()) == Some("exports")
                    && target.first().map(|s| s.as_str()) != Some("exports"))
            {
                self.src.push_str("::");
            }
        }
        if same == target.len() && self.namespace.len() != target.len() && same > 0 {
            // namespace is parent, qualify at least one namespace (and cross fingers)
            uwrite!(self.src, "{}::", target[same - 1]);
        } else {
            for i in target.iter().skip(same) {
                uwrite!(self.src, "{i}::");
            }
        }
    }
}

struct CppInterfaceGenerator<'a> {
    _src: Source,
    r#gen: &'a mut Cpp,
    resolve: &'a Resolve,
    interface: Option<InterfaceId>,
    _name: Option<&'a WorldKey>,
    sizes: SizeAlign,
    in_guest_import: bool,
    pub wasm_import_module: Option<String>,
    #[allow(dead_code)]
    lift_lower_defined: HashSet<Type>,
}

impl CppInterfaceGenerator<'_> {
    fn world(&self) -> WorldId {
        self.r#gen.world_id.unwrap()
    }

    fn is_async(&mut self, func: &Function) -> bool {
        self.r#gen
            .is_async(self.resolve, self._name, func, self.in_guest_import)
    }

    fn types(&mut self, iface: InterfaceId) {
        let iface_data = &self.resolve().interfaces[iface];

        for &id in iface_data.types.values() {
            let ty = &self.resolve().types[id];
            if ty.owner != TypeOwner::Interface(iface) {
                continue;
            }
            if let Some(name) = &ty.name {
                match &ty.kind {
                    TypeDefKind::Resource => {
                        let pascal = name.to_upper_camel_case();
                        uwriteln!(self.r#gen.h_src.src, "class {pascal};");
                    }
                    TypeDefKind::Record(_) => {
                        let pascal = name.to_pascal_case();
                        uwriteln!(self.r#gen.h_src.src, "struct {pascal};");
                        let needs_param = match self.r#gen.opts.ownership {
                            Ownership::Owning => false,
                            Ownership::CoarseBorrowing => !self.r#gen.types.get(id).has_own_handle,
                            Ownership::FineBorrowing => true,
                        };
                        if needs_param {
                            let param_pascal = format!("{name}-param").to_pascal_case();
                            uwriteln!(self.r#gen.h_src.src, "struct {param_pascal};");
                        }
                    }
                    TypeDefKind::Variant(_) => {
                        let pascal = name.to_pascal_case();
                        uwriteln!(self.r#gen.h_src.src, "struct {pascal};");
                    }
                    _ => {}
                }
            }
        }

        // Here we sort the types topologically before emitting code for them,
        // taking into consideration the parameter and return types of functions
        // associated with resource types. This ensures each type is declared
        // before any uses of it.
        for (name, id) in sort_types(self.resolve, &iface_data.types) {
            self.define_type(name, id);
        }
    }

    fn define_type(&mut self, name: &str, id: TypeId) {
        let ty = &self.resolve().types[id];
        match &ty.kind {
            TypeDefKind::Record(record) => self.type_record(id, name, record, &ty.docs),
            TypeDefKind::Resource => self.type_resource(id, name, &ty.docs),
            TypeDefKind::Flags(flags) => self.type_flags(id, name, flags, &ty.docs),
            TypeDefKind::Tuple(tuple) => self.type_tuple(id, name, tuple, &ty.docs),
            TypeDefKind::Enum(enum_) => self.type_enum(id, name, enum_, &ty.docs),
            TypeDefKind::Variant(variant) => self.type_variant(id, name, variant, &ty.docs),
            TypeDefKind::Option(t) => self.type_option(id, name, t, &ty.docs),
            TypeDefKind::Result(r) => self.type_result(id, name, r, &ty.docs),
            TypeDefKind::List(t) => self.type_list(id, name, t, &ty.docs),
            TypeDefKind::Type(t) => self.type_alias(id, name, t, &ty.docs),
            TypeDefKind::Future(t) => self.type_future(id, name, t, &ty.docs),
            TypeDefKind::Stream(t) => self.type_stream(id, name, t, &ty.docs),
            TypeDefKind::Handle(handle) => {
                let ty = &self.resolve.types[id];
                let guest_export = self.is_exported_type(ty);
                let namespc = namespace(self.resolve, &ty.owner, guest_export, &*self.r#gen);
                self.r#gen.h_src.change_namespace(&namespc);
                let pascal = name.to_pascal_case();
                Self::docs(&mut self.r#gen.h_src.src, &ty.docs);
                let inner = match handle {
                    Handle::Own(id) => self.type_name(&Type::Id(*id), &namespc, Flavor::InStruct),
                    Handle::Borrow(id) => format!(
                        "std::reference_wrapper<const {}>",
                        self.type_name(&Type::Id(*id), &namespc, Flavor::InStruct)
                    ),
                };
                uwriteln!(self.r#gen.h_src.src, "using {pascal} = {inner};");
            }
            TypeDefKind::FixedLengthList(t, size) => {
                self.type_fixed_length_list(id, name, t, *size, &ty.docs)
            }
            TypeDefKind::Map(k, v) => self.type_map(id, name, k, v, &ty.docs),
            TypeDefKind::Unknown => unreachable!(),
        }
    }

    /// This describes the C++ side name
    fn func_namespace_name(
        &self,
        func: &Function,
        guest_export: bool,
        cpp_file: bool,
    ) -> (Vec<String>, String) {
        let (object, owner) = match &func.kind {
            FunctionKind::Freestanding => None,
            FunctionKind::Getter => None,
            FunctionKind::Setter => None,
            FunctionKind::Method(i) => Some(i),
            FunctionKind::MethodGetter(i) => Some(i),
            FunctionKind::MethodSetter(i) => Some(i),
            FunctionKind::Static(i) => Some(i),
            FunctionKind::StaticGetter(i) => Some(i),
            FunctionKind::StaticSetter(i) => Some(i),
            FunctionKind::Constructor(i) => Some(i),
            FunctionKind::AsyncFreestanding => None,
            FunctionKind::AsyncMethod(id) => Some(id),
            FunctionKind::AsyncStatic(i) => Some(i),
        }
        .map(|i| {
            let ty = &self.resolve.types[*i];
            (ty.name.as_ref().unwrap().to_pascal_case(), ty.owner)
        })
        .unwrap_or((
            Default::default(),
            self.interface
                .map(TypeOwner::Interface)
                .unwrap_or(TypeOwner::World(self.r#gen.world_id.unwrap())),
        ));
        let mut namespace = namespace(self.resolve, &owner, guest_export, &*self.r#gen);
        let is_drop = is_special_method(func);
        let func_name_h = if !matches!(
            &func.kind,
            FunctionKind::Freestanding
                | FunctionKind::Getter
                | FunctionKind::Setter
                | FunctionKind::AsyncFreestanding
        ) {
            namespace.push(object.clone());
            if let FunctionKind::Constructor(_i) = &func.kind {
                // Fallible constructors return result<T, E> and are static factory methods
                let is_fallible_constructor =
                    self.r#gen.is_fallible_constructor(self.resolve, func);

                if is_fallible_constructor {
                    String::from("Create")
                } else if guest_export && cpp_file {
                    String::from("New")
                } else {
                    object.clone()
                }
            } else {
                match is_drop {
                    SpecialMethod::ResourceDrop => {
                        if guest_export {
                            "ResourceDrop".to_string()
                        } else {
                            "~".to_string() + &object
                        }
                    }
                    SpecialMethod::Dtor => "Dtor".to_string(),
                    SpecialMethod::ResourceNew => "ResourceNew".to_string(),
                    SpecialMethod::ResourceRep => "ResourceRep".to_string(),
                    SpecialMethod::Allocate => "New".to_string(),
                    SpecialMethod::None => match &func.kind {
                        FunctionKind::MethodSetter(_) | FunctionKind::StaticSetter(_) => {
                            format!("set-{}", func.item_name()).to_pascal_case()
                        }
                        _ => func.item_name().to_pascal_case(),
                    },
                }
            }
        } else if let FunctionKind::Setter = &func.kind {
            format!("set-{}", func.item_name()).to_pascal_case()
        } else {
            func.item_name().to_pascal_case()
        };
        (namespace, func_name_h)
    }

    // local patching of borrows function needs more complex solution
    fn patched_wasm_signature(&self, variant: AbiVariant, func: &Function) -> WasmSignature {
        self.resolve.wasm_signature_symmetric(
            self.world(),
            variant,
            func,
            self.r#gen.opts.symmetric,
        )
    }

    // print the signature of the guest export (lowered (wasm) function calling into highlevel)
    fn print_export_signature(&mut self, func: &Function, variant: AbiVariant) -> Vec<String> {
        let is_drop = is_special_method(func);
        let id_type = if self.r#gen.opts.symmetric {
            WasmType::Pointer
        } else {
            WasmType::I32
        };
        let signature = match is_drop {
            SpecialMethod::ResourceDrop => WasmSignature {
                params: vec![id_type],
                results: Vec::new(),
                indirect_params: false,
                retptr: false,
            },
            SpecialMethod::ResourceRep => WasmSignature {
                params: vec![id_type],
                results: vec![WasmType::Pointer],
                indirect_params: false,
                retptr: false,
            },
            SpecialMethod::Dtor => WasmSignature {
                params: vec![WasmType::Pointer],
                results: Vec::new(),
                indirect_params: false,
                retptr: false,
            },
            SpecialMethod::ResourceNew => WasmSignature {
                params: vec![WasmType::Pointer],
                results: vec![id_type],
                indirect_params: false,
                retptr: false,
            },
            SpecialMethod::None => {
                // TODO perhaps remember better names for the arguments
                self.patched_wasm_signature(variant, func)
            }
            SpecialMethod::Allocate => WasmSignature {
                params: vec![],
                results: vec![],
                indirect_params: false,
                retptr: false,
            },
        };
        let mut module_name = self.wasm_import_module.clone();
        let mut symbol_variant = variant;
        if self.r#gen.opts.symmetric
            && matches!(
                variant,
                AbiVariant::GuestExport
                    | AbiVariant::GuestExportAsync
                    | AbiVariant::GuestExportAsyncStackful
            )
        {
            // symmetric doesn't distinguish
            symbol_variant = AbiVariant::GuestImport;
        }
        if matches!(variant, AbiVariant::GuestExport)
            && matches!(
                is_drop,
                SpecialMethod::ResourceNew
                    | SpecialMethod::ResourceDrop
                    | SpecialMethod::ResourceRep
            )
        {
            module_name = Some(String::from("[export]") + &module_name.unwrap());
        }
        let func_name = if self.r#gen.opts.symmetric && matches!(is_drop, SpecialMethod::Dtor) {
            // replace [dtor] with [resource_drop]
            format!("[resource_drop]{}", &func.name[6..])
        } else {
            func.name.clone()
        };
        let module_prefix = module_name.as_ref().map_or(String::default(), |name| {
            let mut res = name.clone();
            res.push('#');
            res
        });
        let export_name = match module_name {
            Some(ref module_name) => make_external_symbol(&module_name, &func_name, symbol_variant),
            None => make_external_component(&func_name),
        };
        let export_name = if !self.r#gen.opts.symmetric
            && matches!(
                variant,
                AbiVariant::GuestExportAsync | AbiVariant::GuestExportAsyncStackful
            ) {
            export_name
        } else {
            export_name + symbol_extensions(func)
        };
        if module_name.is_none() {
            self.r#gen.exported_symbols.push(export_name.clone());
        }
        let export_prefix = self.r#gen.opts.export_prefix.clone().unwrap_or_default();
        // `--async-api future` has no coroutine task, the extern "C" function
        // calls the user function directly
        let export_task =
            matches!(variant, AbiVariant::GuestExportAsync) && !self.r#gen.opts.std_future_api();
        let world_symbol = self.r#gen.opts.symmetric
            && module_name.is_none()
            && matches!(variant, AbiVariant::GuestExport);
        if export_task {
            self.r#gen.dependencies.needs_wit = true;
            uwrite!(
                self.r#gen.c_src.src,
                "static wit::Task<void> __wasm_export_{export_prefix}{export_name}_task("
            );
            if self.r#gen.opts.symmetric {
                // reports the completion of the call to the caller
                self.r#gen
                    .c_src
                    .src
                    .push_str("wit::detail::ExportTask* _task");
            }
        } else {
            if self.r#gen.opts.symmetric {
                if world_symbol {
                    // A function of the world can have the same name as a C++
                    // namespace, so use a different name for it in C++. Only
                    // a declaration can specify the symbol.
                    let result = signature
                        .results
                        .first()
                        .map_or("void", |ty| self.r#gen.opts.wasm_type(*ty));
                    let args = signature
                        .params
                        .iter()
                        .map(|ty| self.r#gen.opts.wasm_type(*ty))
                        .collect::<Vec<_>>()
                        .join(", ");
                    uwriteln!(
                        self.r#gen.c_src.src,
                        r#"extern "C" {result} __wasm_export_{export_prefix}{export_name}({args}) __asm__("{export_prefix}{export_name}");"#
                    );
                }
                uwriteln!(self.r#gen.c_src.src, r#"extern "C" "#);
            } else {
                uwriteln!(
                    self.r#gen.c_src.src,
                    r#"extern "C" __attribute__((__export_name__("{module_prefix}{func_name}")))"#
                );
            }
            self.r#gen
                .c_src
                .src
                .push_str(if matches!(variant, AbiVariant::GuestExportAsync) {
                    // the event subscription (null if completed)
                    "uint8_t*"
                } else if signature.results.is_empty() {
                    "void"
                } else {
                    self.r#gen.opts.wasm_type(signature.results[0])
                });
            self.r#gen.c_src.src.push_str(" ");
            // Add prefix to C ABI export functions to avoid conflicts with C++ namespaces
            if !self.r#gen.opts.symmetric || world_symbol {
                self.r#gen.c_src.src.push_str("__wasm_export_");
            }
            self.r#gen.c_src.src.push_str(&export_prefix);
            self.r#gen.c_src.src.push_str(&export_name);
            self.r#gen.c_src.src.push_str("(");
        }
        let mut first_arg = !(self.r#gen.opts.symmetric && export_task);
        let mut params = Vec::new();
        for (n, ty) in signature.params.iter().enumerate() {
            let name = format!("arg{n}");
            if !first_arg {
                self.r#gen.c_src.src.push_str(", ");
            } else {
                first_arg = false;
            }
            self.r#gen
                .c_src
                .src
                .push_str(self.r#gen.opts.wasm_type(*ty));
            self.r#gen.c_src.src.push_str(" ");
            self.r#gen.c_src.src.push_str(&name);
            params.push(name);
        }
        self.r#gen.c_src.src.push_str(")\n");
        params
    }

    fn high_level_signature(
        &mut self,
        func: &Function,
        abi_variant: AbiVariant,
        outer_namespace: &[String],
    ) -> HighlevelSignature {
        let mut res = HighlevelSignature::default();

        let is_export = matches!(
            abi_variant,
            AbiVariant::GuestExport
                | AbiVariant::GuestExportAsync
                | AbiVariant::GuestExportAsyncStackful
        );
        let (namespace, func_name_h) = self.func_namespace_name(func, is_export, false);
        res.name = func_name_h;
        res.namespace = namespace;
        let is_drop = is_special_method(func);
        // we might want to separate c_sig and h_sig
        // let mut sig = String::new();

        // Check if this is a fallible constructor (returns result<T, E>)
        let is_fallible_constructor = self.r#gen.is_fallible_constructor(self.resolve, func);

        if self.r#gen.opts.symmetric && matches!(is_drop, SpecialMethod::ResourceNew) {
            res.result = "uint8_t*".into();
        } else
        // not for ctor nor imported dtor on guest (except fallible constructors)
        if (!matches!(&func.kind, FunctionKind::Constructor(_)) || is_fallible_constructor)
            && !(matches!(is_drop, SpecialMethod::ResourceDrop)
                && matches!(abi_variant, AbiVariant::GuestImport))
        {
            if matches!(is_drop, SpecialMethod::Allocate) {
                res.result.push_str("Owned");
            } else if let Some(ty) = &func.result {
                res.result.push_str(
                    &(self.type_name(ty, outer_namespace, Flavor::Result(abi_variant))
                        + if matches!(is_drop, SpecialMethod::ResourceRep) {
                            "*"
                        } else {
                            ""
                        }),
                );
            } else {
                res.result = "void".into();
            }
            if matches!(
                abi_variant,
                AbiVariant::GuestImportAsync
                    | AbiVariant::GuestExportAsync
                    | AbiVariant::GuestExportAsyncStackful
            ) {
                if self.r#gen.opts.std_future_api() {
                    self.r#gen.dependencies.needs_future = true;
                    res.result = format!("std::future<{}>", res.result);
                } else {
                    self.r#gen.dependencies.needs_wit = true;
                    res.result = format!("wit::Task<{}>", res.result);
                }
            }
            if matches!(abi_variant, AbiVariant::GuestExport)
                && abi::guest_export_needs_post_return(self.resolve, func)
            {
                res.post_return = true;
            }
        }
        if (matches!(
            func.kind,
            FunctionKind::Static(_)
                | FunctionKind::StaticGetter(_)
                | FunctionKind::StaticSetter(_)
                | FunctionKind::AsyncStatic(_)
        ) || is_fallible_constructor)
            && !(matches!(&is_drop, SpecialMethod::ResourceDrop)
                && matches!(abi_variant, AbiVariant::GuestImport))
        {
            res.static_member = true;
        }
        for (
            i,
            Param {
                name, ty: param, ..
            },
        ) in func.params.iter().enumerate()
        {
            if i == 0
                && name == "self"
                && (matches!(
                    &func.kind,
                    FunctionKind::Method(_)
                        | FunctionKind::MethodGetter(_)
                        | FunctionKind::MethodSetter(_)
                        | FunctionKind::AsyncMethod(_)
                ) || (matches!(&is_drop, SpecialMethod::ResourceDrop)
                    && matches!(abi_variant, AbiVariant::GuestImport)))
            {
                res.implicit_self = true;
                continue;
            }
            if self.r#gen.opts.symmetric
                && matches!(
                    &is_drop,
                    SpecialMethod::ResourceRep | SpecialMethod::ResourceDrop
                )
            {
                res.arguments
                    .push((name.to_snake_case(), "uint8_t*".into()));
            } else {
                let is_pointer =
                    if matches!(&is_drop, SpecialMethod::Dtor | SpecialMethod::ResourceNew) {
                        "*"
                    } else {
                        ""
                    };
                res.arguments.push((
                    to_c_ident(name),
                    self.type_name(param, &res.namespace, Flavor::Argument(abi_variant))
                        + is_pointer,
                ));
            }
        }
        // default to non-const when exporting a method
        let import = matches!(
            abi_variant,
            AbiVariant::GuestImport | AbiVariant::GuestImportAsync
        );
        if matches!(
            func.kind,
            FunctionKind::Method(_)
                | FunctionKind::MethodGetter(_)
                | FunctionKind::MethodSetter(_)
                | FunctionKind::AsyncMethod(_)
        ) && import
        {
            res.const_member = true;
        }
        res
    }

    fn print_signature(
        &mut self,
        func: &Function,
        variant: AbiVariant,
        import: bool,
    ) -> Vec<String> {
        let is_special = is_special_method(func);
        // we want to separate the lowered signature (wasm) and the high level signature
        let from_namespace = self.r#gen.h_src.namespace.clone();
        let cpp_sig = self.high_level_signature(func, variant, &from_namespace);
        if cpp_sig.static_member {
            self.r#gen.h_src.src.push_str("static ");
        }
        self.r#gen.h_src.src.push_str(&cpp_sig.result);
        if !cpp_sig.result.is_empty() {
            self.r#gen.h_src.src.push_str(" ");
        }
        self.r#gen.h_src.src.push_str(&cpp_sig.name);
        self.r#gen.h_src.src.push_str("(");
        for (num, (arg, typ)) in cpp_sig.arguments.iter().enumerate() {
            if num > 0 {
                self.r#gen.h_src.src.push_str(", ");
            }
            self.r#gen.h_src.src.push_str(typ);
            self.r#gen.h_src.src.push_str(" ");
            self.r#gen.h_src.src.push_str(arg);
        }
        self.r#gen.h_src.src.push_str(")");
        if cpp_sig.const_member {
            self.r#gen.h_src.src.push_str(" const");
        }
        match (&is_special, &variant) {
            (SpecialMethod::Allocate, _) => {
                uwriteln!(
                    self.r#gen.h_src.src,
                    "{{\
                    return {OWNED_CLASS_NAME}(new {}({}));\
                }}",
                    cpp_sig.namespace.last().unwrap(),
                    cpp_sig
                        .arguments
                        .iter()
                        .map(|(arg, _)| move_if_necessary(arg))
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                // body is inside the header
                return Vec::default();
            }
            (SpecialMethod::Dtor, AbiVariant::GuestImport) => {
                uwrite!(
                    self.r#gen.h_src.src,
                    "{{\
                    delete {};\
                }}",
                    cpp_sig.arguments.first().unwrap().0
                );
            }
            _ => self.r#gen.h_src.src.push_str(";\n"),
        }
        //        drop(cpp_sig);

        // we want to separate the lowered signature (wasm) and the high level signature
        if !import
            && !matches!(
                &is_special,
                SpecialMethod::ResourceDrop
                    | SpecialMethod::ResourceNew
                    | SpecialMethod::ResourceRep
            )
        {
            self.print_export_signature(func, variant)
        } else {
            // recalulate with c file namespace
            let c_namespace = self.r#gen.c_src.namespace.clone();
            let cpp_sig = self.high_level_signature(func, variant, &c_namespace);
            let mut params = Vec::new();
            self.r#gen.c_src.src.push_str(&cpp_sig.result);
            if !cpp_sig.result.is_empty() {
                self.r#gen.c_src.src.push_str(" ");
            }
            self.r#gen.c_src.qualify(&cpp_sig.namespace);
            self.r#gen.c_src.src.push_str(&cpp_sig.name);
            self.r#gen.c_src.src.push_str("(");
            if cpp_sig.implicit_self {
                params.push("(*this)".into());
            }
            for (num, (arg, typ)) in cpp_sig.arguments.iter().enumerate() {
                if num > 0 {
                    self.r#gen.c_src.src.push_str(", ");
                }
                self.r#gen.c_src.src.push_str(typ);
                self.r#gen.c_src.src.push_str(" ");
                self.r#gen.c_src.src.push_str(arg);
                params.push(arg.clone());
            }
            self.r#gen.c_src.src.push_str(")");
            if cpp_sig.const_member {
                self.r#gen.c_src.src.push_str(" const");
            }
            self.r#gen.c_src.src.push_str("\n");
            params
        }
    }

    fn generate_function(&mut self, func: &Function, owner: &TypeOwner, variant: AbiVariant) {
        fn class_namespace(
            cifg: &CppInterfaceGenerator,
            func: &Function,
            variant: AbiVariant,
        ) -> Vec<String> {
            let owner = &cifg.resolve.types[match &func.kind {
                FunctionKind::Static(id) => *id,
                FunctionKind::AsyncStatic(id) => *id,
                FunctionKind::Method(id) => *id,
                FunctionKind::AsyncMethod(id) => *id,
                _ => panic!("special func should be static"),
            }];
            let mut namespace = namespace(
                cifg.resolve,
                &owner.owner,
                matches!(
                    variant,
                    AbiVariant::GuestExport
                        | AbiVariant::GuestExportAsync
                        | AbiVariant::GuestExportAsyncStackful
                ),
                &*cifg.r#gen,
            );
            namespace.push(owner.name.as_ref().unwrap().to_upper_camel_case());
            namespace
        }

        let export = matches!(
            variant,
            AbiVariant::GuestExport
                | AbiVariant::GuestExportAsync
                | AbiVariant::GuestExportAsyncStackful
        );
        if func.docs.contents.is_some() && !self.r#gen.h_src.src.ends_with('\n') {
            uwriteln!(self.r#gen.h_src.src, "");
        }
        Self::docs(&mut self.r#gen.h_src.src, &func.docs);
        let params = self.print_signature(func, variant, !export);
        let special = is_special_method(func);
        if matches!(special, SpecialMethod::None) {
            self.generate_futures_and_streams(func, variant);
        }
        if !matches!(special, SpecialMethod::Allocate) {
            self.r#gen.c_src.src.push_str("{\n");
            let needs_dealloc = if self.r#gen.opts.api_style == APIStyle::Symmetric
                && matches!(variant, AbiVariant::GuestExport)
                && ((!self.r#gen.opts.symmetric
                    && symmetric::needs_dealloc(self.resolve, &func.params))
                    || (self.r#gen.opts.symmetric
                        && symmetric::has_non_canonical_list(self.resolve, &func.params)))
            {
                self.r#gen
                    .c_src
                    .src
                    .push_str("std::vector<void*> _deallocate;\n");
                self.r#gen.dependencies.needs_vector = true;
                true
            } else {
                false
            };
            let lift_lower = if self.r#gen.opts.symmetric {
                LiftLower::Symmetric
            } else if export {
                LiftLower::LiftArgsLowerResults
            } else {
                LiftLower::LowerArgsLiftResults
            };
            match is_special_method(func) {
                SpecialMethod::ResourceDrop => match lift_lower {
                    LiftLower::LiftArgsLowerResults => {
                        let module_name =
                            String::from("[export]") + &self.wasm_import_module.clone().unwrap();
                        let wasm_sig =
                            self.declare_import(&module_name, &func.name, &[WasmType::I32], &[]);
                        uwriteln!(
                            self.r#gen.c_src.src,
                            "{wasm_sig}({});",
                            func.params.first().unwrap().name
                        );
                    }
                    LiftLower::LowerArgsLiftResults => {
                        let module_name =
                            self.wasm_import_module.as_ref().map(|e| e.clone()).unwrap();
                        let name =
                            self.declare_import(&module_name, &func.name, &[WasmType::I32], &[]);
                        uwriteln!(
                            self.r#gen.c_src.src,
                            "   if (handle>=0) {{
                                {name}(handle);
                            }}"
                        );
                    }
                    LiftLower::Symmetric => {
                        let module_name =
                            self.wasm_import_module.as_ref().map(|e| e.clone()).unwrap();
                        if matches!(variant, AbiVariant::GuestExport) {
                            let mut namespace = class_namespace(self, func, variant);
                            self.r#gen.c_src.qualify(&namespace);
                            self.r#gen.c_src.src.push_str("Dtor((");
                            let classname = namespace.pop().unwrap_or_default();
                            self.r#gen.c_src.qualify(&namespace);
                            uwriteln!(
                                self.r#gen.c_src.src,
                                "{classname}*){});",
                                func.params.first().unwrap().name
                            );
                        } else {
                            // not our own destructor if the same interface is
                            // exported as well
                            let module_name =
                                self.r#gen.import_prefix.clone().unwrap_or_default() + &module_name;
                            let name = self.declare_import(
                                &module_name,
                                &func.name,
                                &[WasmType::Pointer],
                                &[],
                            );
                            uwriteln!(
                                self.r#gen.c_src.src,
                                "   if (handle!=nullptr) {{
                                {name}(handle);
                            }}"
                            );
                        }
                    }
                },
                SpecialMethod::Dtor => {
                    let classname = class_namespace(self, func, variant).join("::");
                    if self.r#gen.opts.symmetric {
                        uwriteln!(
                            self.r#gen.c_src.src,
                            "{}::ResourceDrop(({})arg0);",
                            classname,
                            self.r#gen.opts.ptr_type()
                        );
                    } else {
                        uwriteln!(
                            self.r#gen.c_src.src,
                            "reinterpret_cast<{classname}*>(arg0)->handle=-1;"
                        );
                        uwriteln!(
                            self.r#gen.c_src.src,
                            "{0}::Dtor(reinterpret_cast<{0}*>(arg0));",
                            classname
                        );
                    }
                }
                SpecialMethod::ResourceNew => {
                    if self.r#gen.opts.symmetric {
                        uwriteln!(
                            self.r#gen.c_src.src,
                            "return reinterpret_cast<{}>({});",
                            self.r#gen.opts.ptr_type(),
                            func.params.first().unwrap().name
                        );
                    } else {
                        let module_name = String::from("[export]")
                            + &self.wasm_import_module.as_ref().map(|e| e.clone()).unwrap();
                        let wasm_sig = self.declare_import(
                            &module_name,
                            &func.name,
                            &[WasmType::Pointer],
                            &[WasmType::I32],
                        );
                        uwriteln!(
                            self.r#gen.c_src.src,
                            "return {wasm_sig}(({}){});",
                            self.r#gen.opts.ptr_type(),
                            func.params.first().unwrap().name
                        );
                    }
                }
                SpecialMethod::ResourceRep => {
                    if self.r#gen.opts.symmetric {
                        let classname = class_namespace(self, func, variant).join("::");
                        uwriteln!(
                            self.r#gen.c_src.src,
                            "return reinterpret_cast<{}*>({});",
                            classname,
                            func.params.first().unwrap().name
                        );
                    } else {
                        let module_name =
                            String::from("[export]") + &self.wasm_import_module.clone().unwrap();
                        let wasm_sig = self.declare_import(
                            &module_name,
                            &func.name,
                            &[WasmType::I32],
                            &[WasmType::Pointer],
                        );
                        let classname = class_namespace(self, func, variant).join("::");
                        uwriteln!(
                            self.r#gen.c_src.src,
                            "return ({}*){wasm_sig}({});",
                            classname,
                            func.params.first().unwrap().name
                        );
                    }
                }
                SpecialMethod::Allocate => unreachable!(),
                SpecialMethod::None => {
                    // normal methods
                    let namespace = if matches!(
                        func.kind,
                        FunctionKind::Freestanding
                            | FunctionKind::Getter
                            | FunctionKind::Setter
                            | FunctionKind::AsyncFreestanding
                    ) {
                        namespace(
                            self.resolve,
                            owner,
                            matches!(
                                variant,
                                AbiVariant::GuestExport
                                    | AbiVariant::GuestExportAsync
                                    | AbiVariant::GuestExportAsyncStackful
                            ),
                            &*self.r#gen,
                        )
                    } else {
                        let owner = &self.resolve.types[match &func.kind {
                            FunctionKind::Static(id) => *id,
                            FunctionKind::StaticGetter(id) => *id,
                            FunctionKind::StaticSetter(id) => *id,
                            FunctionKind::Constructor(id) => *id,
                            FunctionKind::Method(id) => *id,
                            FunctionKind::MethodGetter(id) => *id,
                            FunctionKind::MethodSetter(id) => *id,
                            FunctionKind::Freestanding => unreachable!(),
                            FunctionKind::Getter => unreachable!(),
                            FunctionKind::Setter => unreachable!(),
                            FunctionKind::AsyncFreestanding => unreachable!(),
                            FunctionKind::AsyncMethod(id) => *id,
                            FunctionKind::AsyncStatic(id) => *id,
                        }]
                        .clone();
                        let mut namespace = namespace(
                            self.resolve,
                            &owner.owner,
                            matches!(
                                variant,
                                AbiVariant::GuestExport
                                    | AbiVariant::GuestExportAsync
                                    | AbiVariant::GuestExportAsyncStackful
                            ),
                            &*self.r#gen,
                        );
                        namespace.push(owner.name.as_ref().unwrap().to_upper_camel_case());
                        namespace
                    };
                    let mut f = FunctionBindgen::new(self, params);
                    if !export {
                        f.namespace = namespace.clone();
                    }
                    f.variant = variant;
                    f.needs_dealloc = needs_dealloc;
                    f.has_result = func.result.is_some();
                    let is_async = matches!(
                        variant,
                        AbiVariant::GuestImportAsync
                            | AbiVariant::GuestExportAsync
                            | AbiVariant::GuestExportAsyncStackful
                    );
                    abi::call(
                        f.r#gen.resolve,
                        f.r#gen.world(),
                        variant,
                        lift_lower,
                        func,
                        &mut f,
                        is_async,
                    );
                    let ret_area_decl = f.emit_ret_area_if_needed();
                    let needs_argument_buffers = f.needs_argument_buffers;
                    let needs_borrowed_handles = f.needs_borrowed_handles;
                    let mut code = format!("{}{}", ret_area_decl, String::from(f.src));
                    if needs_argument_buffers {
                        self.r#gen.dependencies.needs_memory = true;
                        self.r#gen.dependencies.needs_vector = true;
                        // shared because a std::future outlives this function
                        code.insert_str(
                            0,
                            "struct ArgumentBuffers {
                                std::vector<void*> list;
                                ArgumentBuffers() = default;
                                ArgumentBuffers(ArgumentBuffers const&) = delete;
                                ~ArgumentBuffers() { for (void* i: list) { free(i); } }
                            };
                            auto _argument_buffers = std::make_shared<ArgumentBuffers>();\n",
                        );
                    }
                    if needs_borrowed_handles {
                        self.r#gen.dependencies.needs_wit = true;
                        // shared because a std::future outlives this function
                        code.insert_str(
                            0,
                            "auto _borrowed_handles = std::make_shared<wit::BorrowedHandles>();\n",
                        );
                    }
                    if self.r#gen.opts.std_future_api()
                        && matches!(variant, AbiVariant::GuestExportAsync)
                    {
                        // closes the lambda which writes the results
                        code.push_str("});\n");
                    } else if self.r#gen.opts.symmetric
                        && matches!(variant, AbiVariant::GuestExportAsync)
                    {
                        // the results are written, wake up the caller
                        code.push_str("_task->complete();\nco_return;\n");
                    }
                    self.r#gen.c_src.src.push_str(&code);
                }
            }
            self.r#gen.c_src.src.push_str("}\n");
            if self.r#gen.opts.std_future_api() && matches!(variant, AbiVariant::GuestExportAsync) {
                // the extern "C" function was generated above
            } else if self.r#gen.opts.symmetric && matches!(variant, AbiVariant::GuestExportAsync) {
                let sig = self.patched_wasm_signature(variant, func);
                let module_name = self.wasm_import_module.clone();
                let func_name = &func.name;
                let export_name = match module_name {
                    Some(ref module_name) => {
                        make_external_symbol(module_name, func_name, AbiVariant::GuestImport)
                    }
                    None => make_external_component(func_name),
                } + symbol_extensions(func);
                let export_prefix = self.r#gen.opts.export_prefix.clone().unwrap_or_default();
                let mut param_decls = Vec::new();
                let mut param_names = vec![String::from("_task")];
                for (n, ty) in sig.params.iter().enumerate() {
                    let name = format!("arg{n}");
                    param_decls.push(format!("{} {name}", self.r#gen.opts.wasm_type(*ty)));
                    param_names.push(name);
                }
                let param_decls_str = param_decls.join(", ");
                let param_names_str = param_names.join(", ");
                uwriteln!(
                    self.r#gen.c_src.src,
                    r#"extern "C" uint8_t* {export_prefix}{export_name}({param_decls_str}) {{
                        return wit::detail::start_task_symmetric([=](wit::detail::ExportTask* _task) {{
                            return __wasm_export_{export_prefix}{export_name}_task({param_names_str});
                        }});
                    }}"#
                );
            } else if matches!(variant, AbiVariant::GuestExportAsync) {
                let sig = self.resolve.wasm_signature(self.world(), variant, func);
                let module_name = self.wasm_import_module.clone();
                let func_name = &func.name;
                let module_prefix = module_name.as_ref().map_or(String::default(), |name| {
                    let mut res = name.clone();
                    res.push('#');
                    res
                });
                let export_name = match module_name {
                    Some(ref module_name) => make_external_symbol(module_name, func_name, variant),
                    None => make_external_component(func_name),
                };
                let export_prefix = self.r#gen.opts.export_prefix.clone().unwrap_or_default();
                let mut param_decls = Vec::new();
                let mut param_names = Vec::new();
                for (n, ty) in sig.params.iter().enumerate() {
                    let name = format!("arg{n}");
                    param_decls.push(format!("{} {name}", wit_bindgen_c::wasm_type(*ty)));
                    param_names.push(name);
                }
                let param_decls_str = param_decls.join(", ");
                let param_names_str = param_names.join(", ");
                uwriteln!(
                    self.r#gen.c_src.src,
                    r#"extern "C" __attribute__((__export_name__("[async-lift]{module_prefix}{func_name}")))
                    int32_t __wasm_export_{export_prefix}{export_name}({param_decls_str}) {{
                        return wit::detail::start_task([=]() {{
                            return __wasm_export_{export_prefix}{export_name}_task({param_names_str});
                        }});
                    }}
                    extern "C" __attribute__((__export_name__("[callback][async-lift]{module_prefix}{func_name}")))
                    int32_t __wasm_export_{export_prefix}{export_name}_callback(uint32_t event0, uint32_t event1, uint32_t event2) {{
                        return wit::detail::callback(event0, event1, event2);
                    }}"#
                );
            }
            // cabi_post
            if !matches!(lift_lower, LiftLower::Symmetric)
                && matches!(variant, AbiVariant::GuestExport)
                && abi::guest_export_needs_post_return(self.resolve, func)
            {
                let sig = self.patched_wasm_signature(variant, func);
                let module_name = self.wasm_import_module.as_ref().map(|e| e.clone());
                let export_name = match module_name {
                    Some(ref module_name) => {
                        format!("{module_name}#{}", func.name)
                    }
                    None => make_external_component(&func.name),
                };
                let import_name = match module_name {
                    Some(ref module_name) => make_external_symbol(
                        module_name,
                        &func.name,
                        if self.r#gen.opts.symmetric {
                            AbiVariant::GuestImport
                        } else {
                            AbiVariant::GuestExport
                        },
                    ),
                    None => make_external_component(&func.name),
                };
                uwriteln!(
                    self.r#gen.c_src.src,
                    "extern \"C\" __attribute__((__weak__, __export_name__(\"cabi_post_{export_name}\")))"
                );
                uwrite!(self.r#gen.c_src.src, "void cabi_post_{import_name}(");

                let mut params = Vec::new();
                for (i, result) in sig.results.iter().enumerate() {
                    let name = format!("arg{i}");
                    uwrite!(
                        self.r#gen.c_src.src,
                        "{} {name}",
                        self.r#gen.opts.wasm_type(*result)
                    );
                    params.push(name);
                }
                if sig.retptr && self.r#gen.opts.symmetric {
                    let name = "retptr";
                    uwrite!(
                        self.r#gen.c_src.src,
                        "{} {name}",
                        self.r#gen.opts.wasm_type(WasmType::Pointer)
                    );
                    params.push(name.into());
                }
                self.r#gen.c_src.src.push_str(") {\n");

                let mut f = FunctionBindgen::new(self, params.clone());
                f.params = params;
                abi::post_return(f.r#gen.resolve, f.r#gen.world(), func, &mut f);
                let ret_area_decl = f.emit_ret_area_if_needed();
                let code = format!("{}{}", ret_area_decl, String::from(f.src));
                self.r#gen.c_src.src.push_str(&code);
                self.r#gen.c_src.src.push_str("}\n");
            }
        }
    }

    // pub fn type_path(&self, id: TypeId, owned: bool) -> String {
    //     self.type_path_with_name(
    //         id,
    //         if owned {
    //             self.result_name(id)
    //         } else {
    //             self.param_name(id)
    //         },
    //     )
    // }

    // fn type_path_with_name(&self, id: TypeId, name: String) -> String {
    //     if let TypeOwner::Interface(id) = self.resolve.types[id].owner {
    //         if let Some(path) = self.path_to_interface(id) {
    //             return format!("{path}::{name}");
    //         }
    //     }
    //     name
    // }

    // fn path_to_interface(&self, interface: InterfaceId) -> Option<String> {
    //     let iface = &self.resolve.interfaces[interface];
    //     let name = iface.name.as_ref().unwrap();
    //     let mut full_path = String::new();
    //     full_path.push_str(name);
    //     Some(full_path)
    // }

    // fn param_name(&self, ty: TypeId) -> String {
    //     self.resolve.types[ty]
    //         .name
    //         .as_ref()
    //         .unwrap()
    //         .to_upper_camel_case()
    // }

    // fn result_name(&self, ty: TypeId) -> String {
    //     self.resolve.types[ty]
    //         .name
    //         .as_ref()
    //         .unwrap()
    //         .to_upper_camel_case()
    // }

    fn generate_futures_and_streams(&mut self, func: &Function, variant: AbiVariant) {
        // the std::future based API uses lower_future/lift_future instead of vtables
        if self.r#gen.opts.std_future_api() {
            return;
        }
        let export = matches!(
            variant,
            AbiVariant::GuestExport
                | AbiVariant::GuestExportAsync
                | AbiVariant::GuestExportAsyncStackful
        );
        let prefix = if export { "[export]" } else { "" };
        let base_module = self
            .wasm_import_module
            .as_ref()
            .map(|e| {
                if !export {
                    self.r#gen
                        .import_prefix
                        .as_ref()
                        .cloned()
                        .unwrap_or_default()
                        + e
                } else {
                    e.clone()
                }
            })
            .unwrap_or_else(|| "$root".to_string());
        let module = format!("{prefix}{base_module}");
        for (index, ty) in func
            .find_futures_and_streams(self.resolve)
            .into_iter()
            .enumerate()
        {
            match &self.resolve.types[ty].kind {
                TypeDefKind::Future(payload) => {
                    let payload = *payload;
                    self.generate_future_or_stream_vtable(
                        true,
                        &module,
                        index,
                        &func.name,
                        payload.as_ref(),
                    );
                }
                TypeDefKind::Stream(payload) => {
                    let payload = *payload;
                    self.generate_future_or_stream_vtable(
                        false,
                        &module,
                        index,
                        &func.name,
                        payload.as_ref(),
                    );
                }
                _ => unreachable!(),
            }
        }
    }

    fn generate_future_or_stream_vtable(
        &mut self,
        is_future: bool,
        module: &str,
        index: usize,
        func_name: &str,
        payload_type: Option<&Type>,
    ) {
        let cpp_ty = self.optional_type_name(payload_type, &[], Flavor::InStruct);
        let ordinal = {
            let seen = if is_future {
                &mut self.r#gen.future_vtables
            } else {
                &mut self.r#gen.stream_vtables
            };
            if !seen.insert(cpp_ty.clone()) {
                return;
            }
            seen.len() - 1
        };
        self.r#gen.dependencies.needs_wit = true;

        let kind_str = if is_future { "future" } else { "stream" };
        let camel_str = if is_future { "Future" } else { "Stream" };
        let id = format!("{kind_str}_{ordinal}");

        if self.r#gen.opts.symmetric {
            self.generate_symmetric_vtable(is_future, &cpp_ty, &id, payload_type);
            return;
        }

        let new_import = self.declare_import(
            module,
            &format!("[{kind_str}-new-{index}]{func_name}"),
            &[],
            &[WasmType::I64],
        );
        let rw_params: &[WasmType] = if is_future {
            &[WasmType::I32, WasmType::Pointer]
        } else {
            &[WasmType::I32, WasmType::Pointer, WasmType::Length]
        };
        let read_import = self.declare_import(
            module,
            &format!("[async-lower][{kind_str}-read-{index}]{func_name}"),
            rw_params,
            &[WasmType::I32],
        );
        let write_import = self.declare_import(
            module,
            &format!("[async-lower][{kind_str}-write-{index}]{func_name}"),
            rw_params,
            &[WasmType::I32],
        );
        let cancel_read_import = self.declare_import(
            module,
            &format!("[{kind_str}-cancel-read-{index}]{func_name}"),
            &[WasmType::I32],
            &[WasmType::I32],
        );
        let cancel_write_import = self.declare_import(
            module,
            &format!("[{kind_str}-cancel-write-{index}]{func_name}"),
            &[WasmType::I32],
            &[WasmType::I32],
        );
        let drop_readable_import = self.declare_import(
            module,
            &format!("[{kind_str}-drop-readable-{index}]{func_name}"),
            &[WasmType::I32],
            &[],
        );
        let drop_writable_import = self.declare_import(
            module,
            &format!("[{kind_str}-drop-writable-{index}]{func_name}"),
            &[WasmType::I32],
            &[],
        );

        let (size_expr, align_expr, lower_fn, dealloc_fn, lift_fn) = if let Some(ty) = payload_type
        {
            let size_expr = self.sizes.size(ty).format(POINTER_SIZE_EXPRESSION);
            let align_expr = self.sizes.align(ty).format(POINTER_SIZE_EXPRESSION);

            let mut f_lower = FunctionBindgen::new(self, vec!["value".to_string()]);
            f_lower.variant = AbiVariant::GuestExport;
            abi::lower_to_memory(
                f_lower.r#gen.resolve,
                f_lower.r#gen.world(),
                &mut f_lower,
                "dst".to_string(),
                "value".to_string(),
                ty,
                false,
            );
            let lower_ret = f_lower.emit_ret_area_if_needed();
            let lower_body = format!("{}{}", lower_ret, String::from(f_lower.src));

            let mut f_dealloc = FunctionBindgen::new(self, Vec::new());
            f_dealloc.variant = AbiVariant::GuestExport;
            abi::deallocate_lists_in_types(
                f_dealloc.r#gen.resolve,
                f_dealloc.r#gen.world(),
                std::slice::from_ref(ty),
                &["dst".to_string()],
                true,
                &mut f_dealloc,
            );
            let dealloc_body = String::from(f_dealloc.src);

            let mut f_lift = FunctionBindgen::new(self, Vec::new());
            f_lift.variant = AbiVariant::GuestExportAsync;
            let lift_res = abi::lift_from_memory(
                f_lift.r#gen.resolve,
                f_lift.r#gen.world(),
                &mut f_lift,
                "src".to_string(),
                ty,
                false,
            );
            let lift_ret = f_lift.emit_ret_area_if_needed();
            let lift_ret_expr = if lift_res.starts_with("std::move(") && !lift_res.contains('.') {
                &lift_res[9..]
            } else {
                &lift_res
            };
            let lift_body = format!(
                "{}{}\nreturn {};",
                lift_ret,
                String::from(f_lift.src),
                lift_ret_expr
            );

            (
                size_expr,
                align_expr,
                format!(
                    "static void __wit_{id}_lower({cpp_ty} value, uint8_t *dst) {{\n(void)value;\n(void)dst;\n{lower_body}}}\n"
                ),
                format!(
                    "static void __wit_{id}_dealloc_lists(uint8_t *dst) {{\n(void)dst;\n{dealloc_body}}}\n"
                ),
                format!(
                    "static {cpp_ty} __wit_{id}_lift(uint8_t *src) {{\n(void)src;\n{lift_body}\n}}\n"
                ),
            )
        } else {
            (
                "0".to_string(),
                "1".to_string(),
                format!("static void __wit_{id}_lower(uint8_t *dst) {{ (void)dst; }}\n"),
                format!("static void __wit_{id}_dealloc_lists(uint8_t *dst) {{ (void)dst; }}\n"),
                format!("static void __wit_{id}_lift(uint8_t *src) {{ (void)src; }}\n"),
            )
        };

        let rw_wrappers = if is_future {
            format!(
                r#"static uint32_t __wit_{id}_start_write(uint32_t h, const uint8_t *val) {{
                    return static_cast<uint32_t>({write_import}(static_cast<int32_t>(h), const_cast<uint8_t *>(val)));
                }}
                static uint32_t __wit_{id}_start_read(uint32_t h, uint8_t *val) {{
                    return static_cast<uint32_t>({read_import}(static_cast<int32_t>(h), val));
                }}"#
            )
        } else {
            format!(
                r#"static uint32_t __wit_{id}_start_write(uint32_t h, const uint8_t *val, size_t amt) {{
                    return static_cast<uint32_t>({write_import}(static_cast<int32_t>(h), const_cast<uint8_t *>(val), amt));
                }}
                static uint32_t __wit_{id}_start_read(uint32_t h, uint8_t *val, size_t amt) {{
                    return static_cast<uint32_t>({read_import}(static_cast<int32_t>(h), val, amt));
                }}"#
            )
        };

        uwriteln!(
            self.r#gen.vtable_decls,
            r#"template <>
            const wit::detail::{camel_str}Vtable<{cpp_ty}> *wit::detail::get_{kind_str}_vtable<{cpp_ty}>();
            static uint64_t __wit_{id}_new() {{
                return static_cast<uint64_t>({new_import}());
            }}
            {rw_wrappers}
            static uint32_t __wit_{id}_cancel_write(uint32_t h) {{
                return static_cast<uint32_t>({cancel_write_import}(static_cast<int32_t>(h)));
            }}
            static uint32_t __wit_{id}_cancel_read(uint32_t h) {{
                return static_cast<uint32_t>({cancel_read_import}(static_cast<int32_t>(h)));
            }}
            static void __wit_{id}_drop_writable(uint32_t h) {{
                {drop_writable_import}(static_cast<int32_t>(h));
            }}
            static void __wit_{id}_drop_readable(uint32_t h) {{
                {drop_readable_import}(static_cast<int32_t>(h));
            }}
            {lower_fn}{dealloc_fn}{lift_fn}
            static const wit::detail::{camel_str}Vtable<{cpp_ty}> __wit_{id}_vtable = {{
                {size_expr},
                {align_expr},
                __wit_{id}_lower,
                __wit_{id}_dealloc_lists,
                __wit_{id}_lift,
                __wit_{id}_start_write,
                __wit_{id}_start_read,
                __wit_{id}_cancel_write,
                __wit_{id}_cancel_read,
                __wit_{id}_drop_writable,
                __wit_{id}_drop_readable,
                __wit_{id}_new,
            }};
            template <>
            const wit::detail::{camel_str}Vtable<{cpp_ty}> *wit::detail::get_{kind_str}_vtable<{cpp_ty}>() {{
                return &__wit_{id}_vtable;
            }}
            "#
        );
    }

    /// Symmetric ABI: the stream runtime is implemented in `wit.h`, the vtable
    /// only provides the (memory) representation of the payload.
    fn generate_symmetric_vtable(
        &mut self,
        is_future: bool,
        cpp_ty: &str,
        id: &str,
        payload_type: Option<&Type>,
    ) {
        let kind_str = if is_future { "future" } else { "stream" };
        let camel_str = if is_future { "Future" } else { "Stream" };

        let (size_expr, align_expr, lower_fn, lift_fn) = if let Some(ty) = payload_type {
            let size_expr = self.sizes.size(ty).format(POINTER_SIZE_EXPRESSION);
            let align_expr = self.sizes.align(ty).format(POINTER_SIZE_EXPRESSION);

            let mut f_lower = FunctionBindgen::new(self, vec!["value".to_string()]);
            // the receiver takes ownership of what the value refers to
            f_lower.variant = AbiVariant::GuestExport;
            abi::lower_to_memory(
                f_lower.r#gen.resolve,
                f_lower.r#gen.world(),
                &mut f_lower,
                "dst".to_string(),
                "value".to_string(),
                ty,
                true,
            );
            let lower_ret = f_lower.emit_ret_area_if_needed();
            let lower_body = format!("{}{}", lower_ret, String::from(f_lower.src));

            let mut f_lift = FunctionBindgen::new(self, Vec::new());
            let lift_res = abi::lift_from_memory(
                f_lift.r#gen.resolve,
                f_lift.r#gen.world(),
                &mut f_lift,
                "src".to_string(),
                ty,
                true,
            );
            let lift_ret = f_lift.emit_ret_area_if_needed();
            let lift_ret_expr = if lift_res.starts_with("std::move(") && !lift_res.contains('.') {
                &lift_res[9..]
            } else {
                &lift_res
            };
            let lift_body = format!(
                "{}{}\nreturn {};",
                lift_ret,
                String::from(f_lift.src),
                lift_ret_expr
            );
            (
                size_expr,
                align_expr,
                format!(
                    "static void __wit_{id}_lower({cpp_ty} value, uint8_t *dst) {{\n(void)value;\n(void)dst;\n{lower_body}}}\n"
                ),
                format!(
                    "static {cpp_ty} __wit_{id}_lift(uint8_t *src) {{\n(void)src;\n{lift_body}\n}}\n"
                ),
            )
        } else {
            (
                "0".to_string(),
                "1".to_string(),
                format!("static void __wit_{id}_lower(uint8_t *dst) {{ (void)dst; }}\n"),
                format!("static void __wit_{id}_lift(uint8_t *src) {{ (void)src; }}\n"),
            )
        };

        uwriteln!(
            self.r#gen.vtable_decls,
            r#"template <>
            const wit::detail::{camel_str}Vtable<{cpp_ty}> *wit::detail::get_{kind_str}_vtable<{cpp_ty}>();
            {lower_fn}static void __wit_{id}_dealloc_lists(uint8_t *dst) {{ (void)dst; }}
            {lift_fn}
            static const wit::detail::{camel_str}Vtable<{cpp_ty}> __wit_{id}_vtable = {{
                {size_expr},
                {align_expr},
                __wit_{id}_lower,
                __wit_{id}_dealloc_lists,
                __wit_{id}_lift,
            }};
            template <>
            const wit::detail::{camel_str}Vtable<{cpp_ty}> *wit::detail::get_{kind_str}_vtable<{cpp_ty}>() {{
                return &__wit_{id}_vtable;
            }}
            "#
        );
    }

    // in C this is print_optional_ty
    fn optional_type_name(
        &mut self,
        ty: Option<&Type>,
        from_namespace: &[String],
        flavor: Flavor,
    ) -> String {
        match ty {
            Some(ty) => self.type_name(ty, from_namespace, flavor),
            None => "void".into(),
        }
    }

    /// The type of the elements of a `std::future` based stream, a stream
    /// without payload transfers `wit::Void` elements
    fn stream_payload_type_name(&mut self, ty: Option<&Type>, from_namespace: &[String]) -> String {
        match ty {
            Some(ty) => self.type_name(ty, from_namespace, Flavor::InStruct),
            None => {
                self.r#gen.dependencies.needs_wit = true;
                "wit::Void".into()
            }
        }
    }

    fn scoped_record_name(
        &self,
        id: TypeId,
        from_namespace: &[String],
        guest_export: bool,
        flavor: Flavor,
    ) -> String {
        let name = self.scoped_type_name(id, from_namespace, guest_export);

        if let Flavor::Argument(AbiVariant::GuestImport) = flavor {
            match self.r#gen.opts.ownership {
                Ownership::Owning => name.to_string(),
                Ownership::CoarseBorrowing => {
                    if self.r#gen.types.get(id).has_own_handle {
                        name.to_string()
                    } else {
                        format!("{name}Param")
                    }
                }
                Ownership::FineBorrowing => {
                    format!("{name}Param")
                }
            }
        } else {
            name
        }
    }

    fn scoped_type_name(
        &self,
        id: TypeId,
        from_namespace: &[String],
        guest_export: bool,
    ) -> String {
        let ty = &self.resolve.types[id];
        let namespc = namespace(self.resolve, &ty.owner, guest_export, &*self.r#gen);
        let mut relative = SourceWithState {
            namespace: Vec::from(from_namespace),
            ..Default::default()
        };
        relative.qualify(&namespc);
        format!(
            "{}{}",
            &*relative.src,
            ty.name.as_ref().unwrap().to_pascal_case()
        )
    }

    fn type_name(&mut self, ty: &Type, from_namespace: &[String], flavor: Flavor) -> String {
        match ty {
            Type::Bool => "bool".into(),
            Type::Char => "uint32_t".into(),
            Type::U8 => "uint8_t".into(),
            Type::S8 => "int8_t".into(),
            Type::U16 => "uint16_t".into(),
            Type::S16 => "int16_t".into(),
            Type::U32 => "uint32_t".into(),
            Type::S32 => "int32_t".into(),
            Type::U64 => "uint64_t".into(),
            Type::S64 => "int64_t".into(),
            Type::F32 => "float".into(),
            Type::F64 => "double".into(),
            Type::String => match flavor {
                Flavor::BorrowedArgument => {
                    self.r#gen.dependencies.needs_string_view = true;
                    "std::string_view".into()
                }
                Flavor::Argument(var)
                    if matches!(var, AbiVariant::GuestImport)
                        || self.r#gen.opts.api_style == APIStyle::Symmetric =>
                {
                    self.r#gen.dependencies.needs_string_view = true;
                    "std::string_view".into()
                }
                _ => {
                    self.r#gen.dependencies.needs_wit = true;
                    "wit::string".into()
                }
            },
            Type::Id(id) => match &self.resolve.types[*id].kind {
                TypeDefKind::Record(_) => {
                    let guest_export = self.is_exported_type(&self.resolve.types[*id]);
                    self.scoped_record_name(*id, from_namespace, guest_export, flavor)
                }
                TypeDefKind::Resource => {
                    let guest_export = self.is_exported_type(&self.resolve.types[*id]);
                    self.scoped_type_name(*id, from_namespace, guest_export)
                }
                TypeDefKind::Handle(Handle::Own(id)) => {
                    let mut typename = self.type_name(&Type::Id(*id), from_namespace, flavor);
                    let ty = &self.resolve.types[*id];

                    // Follow type aliases to find the actual resource definition
                    // When a resource is `use`d in another interface, we have a type alias
                    // with the new interface as owner. We need to follow to the original resource.
                    let resource_ty = match &ty.kind {
                        TypeDefKind::Type(Type::Id(resource_id)) => {
                            &self.resolve.types[*resource_id]
                        }
                        _ => ty,
                    };

                    let is_exported = self.is_exported_type(resource_ty);
                    match flavor {
                        Flavor::Argument(
                            AbiVariant::GuestImport | AbiVariant::GuestImportAsync,
                        ) => typename.push_str("&&"),
                        // a reference would dangle, an imported resource is
                        // returned by value
                        Flavor::Result(
                            AbiVariant::GuestExport
                            | AbiVariant::GuestExportAsync
                            | AbiVariant::GuestExportAsyncStackful,
                        ) if !is_exported => (),
                        Flavor::Argument(
                            AbiVariant::GuestExport
                            | AbiVariant::GuestExportAsync
                            | AbiVariant::GuestExportAsyncStackful,
                        )
                        | Flavor::Result(
                            AbiVariant::GuestExport
                            | AbiVariant::GuestExportAsync
                            | AbiVariant::GuestExportAsyncStackful,
                        ) => {
                            // Only exported resources have ::Owned typedef
                            if is_exported {
                                self.r#gen.dependencies.needs_wit = true;
                                typename = format!(
                                    "wit::{RESOURCE_EXPORT_BASE_CLASS_NAME}<{typename}>::{OWNED_CLASS_NAME}"
                                );
                            } else {
                                typename.push_str("&&")
                            }
                        }
                        Flavor::Result(AbiVariant::GuestImport | AbiVariant::GuestImportAsync) => {
                            ()
                        }
                        Flavor::InStruct => (),
                        Flavor::BorrowedArgument => (),
                    }
                    if matches!(flavor, Flavor::InStruct) && is_exported {
                        self.r#gen.dependencies.needs_wit = true;
                        typename = format!(
                            "wit::{RESOURCE_EXPORT_BASE_CLASS_NAME}<{typename}>::{OWNED_CLASS_NAME}"
                        );
                    }
                    typename
                }
                TypeDefKind::Handle(Handle::Borrow(id)) => {
                    "std::reference_wrapper<const ".to_string()
                        + &self.type_name(&Type::Id(*id), from_namespace, flavor)
                        + ">"
                }
                TypeDefKind::Flags(_f) => {
                    let ty = &self.resolve.types[*id];
                    let guest_export = self.is_exported_type(ty);
                    self.scoped_type_name(*id, from_namespace, guest_export)
                }
                TypeDefKind::Tuple(t) => {
                    let types = t.types.iter().fold(String::new(), |mut a, b| {
                        if !a.is_empty() {
                            a += ", ";
                        }
                        a + &self.type_name(b, from_namespace, flavor)
                    });
                    self.r#gen.dependencies.needs_tuple = true;
                    String::from("std::tuple<") + &types + ">"
                }
                TypeDefKind::Variant(_v) => {
                    let ty = &self.resolve.types[*id];
                    let guest_export = self.is_exported_type(ty);
                    self.scoped_type_name(*id, from_namespace, guest_export)
                }
                TypeDefKind::Enum(_e) => {
                    let ty = &self.resolve.types[*id];
                    let guest_export = self.is_exported_type(ty);
                    self.scoped_type_name(*id, from_namespace, guest_export)
                }
                TypeDefKind::Option(o) => {
                    // Template parameters need base types without && or other decorations
                    // For import arguments, use BorrowedArgument flavor to get string_view
                    let template_flavor = match flavor {
                        Flavor::Argument(AbiVariant::GuestImport) => Flavor::BorrowedArgument,
                        _ => Flavor::InStruct,
                    };
                    self.r#gen.dependencies.needs_optional = true;
                    "std::optional<".to_string()
                        + &self.type_name(o, from_namespace, template_flavor)
                        + ">"
                }
                TypeDefKind::Result(r) => {
                    // Template parameters need base types without && or other decorations
                    let template_flavor = Flavor::InStruct;
                    let err_type = r.err.as_ref().map_or(String::from("wit::Void"), |ty| {
                        self.type_name(ty, from_namespace, template_flavor)
                    });
                    self.r#gen.dependencies.needs_expected = true;
                    "std::expected<".to_string()
                        + &self.optional_type_name(r.ok.as_ref(), from_namespace, template_flavor)
                        + ", "
                        + &err_type
                        + ">"
                }
                TypeDefKind::List(ty) => {
                    // For list elements, use BorrowedArgument flavor for imported functions
                    // to get std::string_view instead of wit::string. Otherwise use InStruct
                    // flavor to avoid adding && to owned resources (lists contain values, not rvalue references)
                    let element_flavor = match flavor {
                        Flavor::BorrowedArgument | Flavor::Argument(AbiVariant::GuestImport) => {
                            Flavor::BorrowedArgument
                        }
                        _ => Flavor::InStruct,
                    };
                    let inner = self.type_name(ty, from_namespace, element_flavor);
                    match flavor {
                        Flavor::BorrowedArgument => {
                            self.r#gen.dependencies.needs_span = true;
                            format!("{}<{inner} const>", self.r#gen.opts.span_type())
                        }
                        Flavor::Argument(var)
                            if matches!(var, AbiVariant::GuestImport)
                                || self.r#gen.opts.api_style == APIStyle::Symmetric =>
                        {
                            self.r#gen.dependencies.needs_span = true;
                            // If the list has an owning handle, it must support moving, so can't be const
                            let constness = if self.r#gen.types.get(*id).has_own_handle {
                                ""
                            } else {
                                " const"
                            };
                            format!("{}<{inner}{constness}>", self.r#gen.opts.span_type())
                        }
                        _ => {
                            self.r#gen.dependencies.needs_wit = true;
                            format!("wit::vector<{inner}>")
                        }
                    }
                }
                TypeDefKind::Future(ty) => {
                    if self.r#gen.opts.std_future_api() {
                        self.r#gen.dependencies.needs_future = true;
                        // the payload is owned, whatever the flavor of the
                        // future is (e.g. no std::string_view as argument)
                        format!(
                            "{}<{}>",
                            self.r#gen.opts.future_type(),
                            self.optional_type_name(ty.as_ref(), from_namespace, Flavor::InStruct)
                        )
                    } else {
                        self.r#gen.dependencies.needs_wit = true;
                        let inner = match ty {
                            Some(ty) => self.type_name(ty, from_namespace, Flavor::InStruct),
                            None => "void".to_string(),
                        };
                        format!("wit::FutureReader<{inner}>")
                    }
                }
                TypeDefKind::Stream(ty) => {
                    if self.r#gen.opts.std_future_api() {
                        self.r#gen.dependencies.needs_stream = true;
                        format!(
                            "wit::stream<{}>",
                            self.stream_payload_type_name(ty.as_ref(), from_namespace)
                        )
                    } else {
                        self.r#gen.dependencies.needs_wit = true;
                        let inner = match ty {
                            Some(ty) => self.type_name(ty, from_namespace, Flavor::InStruct),
                            None => "void".to_string(),
                        };
                        format!("wit::StreamReader<{inner}>")
                    }
                }
                TypeDefKind::Type(ty) => self.type_name(ty, from_namespace, flavor),
                TypeDefKind::FixedLengthList(ty, size) => {
                    self.r#gen.dependencies.needs_array = true;
                    format!(
                        "std::array<{}, {size}>",
                        self.type_name(ty, from_namespace, flavor)
                    )
                }
                TypeDefKind::Map(key, value) => {
                    let borrowed = match flavor {
                        Flavor::BorrowedArgument => true,
                        Flavor::Argument(var) => {
                            matches!(var, AbiVariant::GuestImport)
                                || self.r#gen.opts.api_style == APIStyle::Symmetric
                        }
                        _ => false,
                    };
                    let element_flavor = if borrowed {
                        Flavor::BorrowedArgument
                    } else {
                        Flavor::InStruct
                    };
                    let k = self.type_name(key, from_namespace, element_flavor);
                    let v = self.type_name(value, from_namespace, element_flavor);
                    if borrowed {
                        self.r#gen.dependencies.needs_span = true;
                        format!("{}<std::pair<{k}, {v}> const>", self.r#gen.opts.span_type())
                    } else {
                        self.r#gen.dependencies.needs_wit = true;
                        format!("wit::unordered_map<{k}, {v}>")
                    }
                }
                TypeDefKind::Unknown => todo!(),
            },
            Type::ErrorContext => {
                self.r#gen.dependencies.needs_wit = true;
                "wit::ErrorContext".to_string()
            }
        }
    }

    fn declare_import2(
        &self,
        module_name: &str,
        name: &str,
        args: &str,
        result: &str,
        variant: AbiVariant,
    ) -> (String, String) {
        // The prefix avoids conflicts with C++ namespaces, symmetric symbols
        // have to match the name of the export.
        let mut extern_name = if self.r#gen.opts.symmetric {
            String::new()
        } else {
            String::from("__wasm_import_")
        };
        let symbol = make_external_symbol(module_name, name, variant);
        extern_name.push_str(&symbol);
        let import = if self.r#gen.opts.symmetric
            && (module_name.is_empty() || module_name == "$root")
        {
            // A function of the world can have the same name as a C++
            // namespace, so use a different name for it in C++.
            extern_name.insert_str(0, "__wasm_import_");
            format!("extern \"C\" {result} {extern_name}({args}) __asm__(\"{symbol}\");\n")
        } else if self.r#gen.opts.symmetric {
            format!("extern \"C\" {result} {extern_name}({args});\n")
        } else {
            format!(
                "extern \"C\" __attribute__((import_module(\"{module_name}\")))\n __attribute__((import_name(\"{name}\")))\n {result} {extern_name}({args});\n"
            )
        };
        (extern_name, import)
    }

    fn declare_import(
        &mut self,
        module_name: &str,
        name: &str,
        params: &[WasmType],
        results: &[WasmType],
    ) -> String {
        let mut args = String::default();
        for (n, param) in params.iter().enumerate() {
            args.push_str(self.r#gen.opts.wasm_type(*param));
            if n + 1 != params.len() {
                args.push_str(", ");
            }
        }
        let result = if results.is_empty() {
            "void"
        } else {
            self.r#gen.opts.wasm_type(results[0])
        };
        let variant = AbiVariant::GuestImport;
        let (name, code) = self.declare_import2(module_name, name, &args, result, variant);
        self.r#gen.extern_c_decls.push_str(&code);
        name
    }

    fn docs(src: &mut Source, docs: &Docs) {
        if let Some(docs) = docs.contents.as_ref() {
            for line in docs.trim().lines() {
                src.push_str("/// ");
                src.push_str(line);
                src.push_str("\n");
            }
        }
    }

    fn type_record_param(
        &mut self,
        id: TypeId,
        name: &str,
        record: &wit_bindgen_core::wit_parser::Record,
        namespc: &[String],
    ) {
        let (flavor, needs_param_type) = {
            match self.r#gen.opts.ownership {
                Ownership::Owning => (Flavor::InStruct, false),
                Ownership::CoarseBorrowing => {
                    if self.r#gen.types.get(id).has_own_handle {
                        (Flavor::InStruct, false)
                    } else {
                        (Flavor::BorrowedArgument, true)
                    }
                }
                Ownership::FineBorrowing => (Flavor::BorrowedArgument, true),
            }
        };

        if needs_param_type {
            let pascal = format!("{name}-param").to_pascal_case();

            uwriteln!(self.r#gen.h_src.src, "struct {pascal} {{");
            for field in record.fields.iter() {
                let typename = self.type_name(&field.ty, namespc, flavor);
                let fname = to_c_ident(&field.name);
                uwriteln!(self.r#gen.h_src.src, "{typename} {fname};");
            }
            uwriteln!(self.r#gen.h_src.src, "}};");
        }
    }

    /// Whether the resource (or what an alias created by `use` refers to) is
    /// implemented by this component
    fn is_exported_resource(&self, id: TypeId) -> bool {
        let id = wit_bindgen_core::dealias(self.resolve, id);
        self.is_exported_type(&self.resolve.types[id])
    }

    fn is_exported_type(&self, ty: &TypeDef) -> bool {
        match ty.owner {
            TypeOwner::Interface(intf) => {
                // For resources used in export functions, check if the resource's owner
                // interface is in imported_interfaces (which was populated during import())
                !self.r#gen.imported_interfaces.contains(&intf)
            }
            TypeOwner::World(_) => {
                // World-level resources are treated as imports, not exports
                false
            }
            TypeOwner::None => true,
        }
    }
}

impl<'a> wit_bindgen_core::InterfaceGenerator<'a> for CppInterfaceGenerator<'a> {
    fn resolve(&self) -> &'a Resolve {
        self.resolve
    }

    fn type_record(
        &mut self,
        id: TypeId,
        name: &str,
        record: &wit_bindgen_core::wit_parser::Record,
        docs: &wit_bindgen_core::wit_parser::Docs,
    ) {
        let ty = &self.resolve.types[id];
        let guest_export = self.is_exported_type(ty);
        let namespc = namespace(self.resolve, &ty.owner, guest_export, &*self.r#gen);

        if self.r#gen.is_first_definition(&namespc, name) {
            self.r#gen.h_src.change_namespace(&namespc);
            Self::docs(&mut self.r#gen.h_src.src, docs);
            let pascal = name.to_pascal_case();

            uwriteln!(self.r#gen.h_src.src, "struct {pascal} {{");
            for field in record.fields.iter() {
                Self::docs(&mut self.r#gen.h_src.src, &field.docs);
                let typename = self.type_name(&field.ty, &namespc, Flavor::InStruct);
                let fname = to_c_ident(&field.name);
                uwriteln!(self.r#gen.h_src.src, "{typename} {fname};");
            }
            uwriteln!(self.r#gen.h_src.src, "}};");
            self.type_record_param(id, name, record, namespc.as_slice());
        }
    }

    fn type_resource(
        &mut self,
        id: TypeId,
        name: &str,
        _docs: &wit_bindgen_core::wit_parser::Docs,
    ) {
        let type_ = &self.resolve.types[id];
        if let TypeOwner::Interface(intf) = type_.owner {
            let guest_import = self.r#gen.imported_interfaces.contains(&intf);
            let definition = !guest_import;
            let store = self.r#gen.start_new_file(Some(definition));
            let mut world_name = to_c_ident(&self.r#gen.world);
            world_name.push_str("::");
            let namespc = namespace(self.resolve, &type_.owner, !guest_import, &*self.r#gen);
            let pascal = name.to_upper_camel_case();
            let mut user_filename = namespc.clone();
            user_filename.push(pascal.clone());
            if definition {
                uwriteln!(
                    self.r#gen.h_src.src,
                    r#"/* User class definition file, autogenerated once, then user modified
                    * Updated versions of this file are generated into {pascal}.template.
                    */"#
                );
            }
            self.r#gen.h_src.change_namespace(&namespc);

            if !definition {
                self.r#gen.dependencies.needs_imported_resources = true;
            } else {
                self.r#gen.dependencies.needs_exported_resources = true;
            }
            self.r#gen.dependencies.needs_wit = true;

            let base_type = if definition {
                format!("wit::{RESOURCE_EXPORT_BASE_CLASS_NAME}<{pascal}>")
            } else {
                String::from_str("wit::").unwrap() + RESOURCE_IMPORT_BASE_CLASS_NAME
            };
            let derive = format!(" : public {base_type}");
            uwriteln!(self.r#gen.h_src.src, "class {pascal}{derive} {{\n");
            uwriteln!(self.r#gen.h_src.src, "public:\n");
            let variant = if guest_import {
                AbiVariant::GuestImport
            } else {
                AbiVariant::GuestExport
            };
            {
                // destructor
                let name = match variant {
                    AbiVariant::GuestImport => "[resource-drop]",
                    AbiVariant::GuestExport => "[dtor]",
                    AbiVariant::GuestImportAsync => todo!(),
                    AbiVariant::GuestExportAsync => todo!(),
                    AbiVariant::GuestExportAsyncStackful => todo!(),
                }
                .to_string()
                    + name;
                let func = Function {
                    name,
                    kind: FunctionKind::Static(id),
                    params: vec![Param {
                        name: "self".into(),
                        ty: Type::Id(id),
                        span: Default::default(),
                    }],
                    result: None,
                    docs: Docs::default(),
                    stability: Stability::Unknown,
                    span: Default::default(),
                    external_id: None,
                };
                self.generate_function(&func, &TypeOwner::Interface(intf), variant);
            }
            let funcs = self.resolve.interfaces[intf].functions.values();
            for func in funcs {
                if match &func.kind {
                    FunctionKind::Freestanding => false,
                    FunctionKind::Getter => false,
                    FunctionKind::Setter => false,
                    FunctionKind::Method(mid) => *mid == id,
                    FunctionKind::MethodGetter(mid) => *mid == id,
                    FunctionKind::MethodSetter(mid) => *mid == id,
                    FunctionKind::Static(mid) => *mid == id,
                    FunctionKind::StaticGetter(mid) => *mid == id,
                    FunctionKind::StaticSetter(mid) => *mid == id,
                    FunctionKind::Constructor(mid) => *mid == id,
                    FunctionKind::AsyncFreestanding => false,
                    FunctionKind::AsyncMethod(mid) => *mid == id,
                    FunctionKind::AsyncStatic(mid) => *mid == id,
                } {
                    let func_variant = if self.is_async(func) {
                        if guest_import {
                            AbiVariant::GuestImportAsync
                        } else {
                            AbiVariant::GuestExportAsync
                        }
                    } else {
                        variant
                    };
                    self.generate_function(func, &TypeOwner::Interface(intf), func_variant);
                    // For non-fallible constructors on export side, generate a New allocator method
                    // For fallible constructors, the user provides their own Create method
                    let is_fallible_constructor =
                        self.r#gen.is_fallible_constructor(self.resolve, func);

                    if matches!(func.kind, FunctionKind::Constructor(_))
                        && matches!(variant, AbiVariant::GuestExport)
                        && !is_fallible_constructor
                    {
                        // functional safety requires the option to use a different allocator, so move new into the implementation
                        let func2 = Function {
                            name: "$alloc".to_string(),
                            kind: FunctionKind::Static(id),
                            // same params as constructor
                            params: func.params.clone(),
                            result: Some(Type::Id(id)),
                            docs: Docs::default(),
                            stability: Stability::Unknown,
                            span: Default::default(),
                            external_id: None,
                        };
                        self.generate_function(&func2, &TypeOwner::Interface(intf), variant);
                    }
                }
            }

            if !definition {
                // consuming constructor from handle (bindings)
                uwriteln!(self.r#gen.h_src.src, "{pascal}({base_type} &&);",);
                uwriteln!(self.r#gen.h_src.src, "{pascal}({pascal}&&) = default;");
                uwriteln!(
                    self.r#gen.h_src.src,
                    "{pascal}& operator=({pascal}&&) = default;"
                );
                uwriteln!(self.r#gen.h_src.src, "{pascal}(const {pascal}&) = delete;");
                uwriteln!(
                    self.r#gen.h_src.src,
                    "{pascal}& operator=(const {pascal}&) = delete;"
                );
                self.r#gen.c_src.qualify(&namespc);
                uwriteln!(
                    self.r#gen.c_src.src,
                    "{pascal}::{pascal}({base_type}&&b) : {base_type}(std::move(b)) {{}}"
                );
            }
            if matches!(variant, AbiVariant::GuestExport) {
                let id_type = if self.r#gen.opts.symmetric {
                    Type::Id(id)
                } else {
                    Type::S32
                };
                let func = Function {
                    name: "[resource-new]".to_string() + name,
                    kind: FunctionKind::Static(id),
                    params: vec![Param {
                        name: "self".into(),
                        ty: Type::Id(id),
                        span: Default::default(),
                    }],
                    result: Some(id_type),
                    docs: Docs::default(),
                    stability: Stability::Unknown,
                    span: Default::default(),
                    external_id: None,
                };
                self.generate_function(&func, &TypeOwner::Interface(intf), variant);

                let func1 = Function {
                    name: "[resource-rep]".to_string() + name,
                    kind: FunctionKind::Static(id),
                    params: vec![Param {
                        name: "id".into(),
                        ty: id_type,
                        span: Default::default(),
                    }],
                    result: Some(Type::Id(id)),
                    docs: Docs::default(),
                    stability: Stability::Unknown,
                    span: Default::default(),
                    external_id: None,
                };
                self.generate_function(&func1, &TypeOwner::Interface(intf), variant);

                let func2 = Function {
                    name: "[resource-drop]".to_string() + name,
                    kind: FunctionKind::Static(id),
                    params: vec![Param {
                        name: "id".into(),
                        ty: id_type,
                        span: Default::default(),
                    }],
                    result: None,
                    docs: Docs::default(),
                    stability: Stability::Unknown,
                    span: Default::default(),
                    external_id: None,
                };
                self.generate_function(&func2, &TypeOwner::Interface(intf), variant);
            }
            uwriteln!(self.r#gen.h_src.src, "}};\n");
            self.r#gen.finish_file(&user_filename, store);
        } else if matches!(type_.owner, TypeOwner::World(_)) {
            // Handle world-level resources - treat as imported resources
            let guest_export = false; // World-level resources are treated as imports
            let namespc = namespace(self.resolve, &type_.owner, guest_export, &*self.r#gen);
            self.r#gen.h_src.change_namespace(&namespc);

            let pascal = name.to_upper_camel_case();
            self.r#gen.dependencies.needs_imported_resources = true;
            self.r#gen.dependencies.needs_wit = true;

            let base_type = format!("wit::{RESOURCE_IMPORT_BASE_CLASS_NAME}");
            let derive = format!(" : public {base_type}");
            uwriteln!(self.r#gen.h_src.src, "class {pascal}{derive}{{\n");
            uwriteln!(self.r#gen.h_src.src, "public:\n");

            // Add destructor and constructor
            uwriteln!(self.r#gen.h_src.src, "~{pascal}();");
            uwriteln!(
                self.r#gen.h_src.src,
                "{pascal}(wit::{RESOURCE_IMPORT_BASE_CLASS_NAME} &&);"
            );
            uwriteln!(self.r#gen.h_src.src, "{pascal}({pascal}&&) = default;");
            uwriteln!(
                self.r#gen.h_src.src,
                "{pascal}& operator=({pascal}&&) = default;"
            );
            uwriteln!(self.r#gen.h_src.src, "}};\n");
        }
    }

    fn type_flags(
        &mut self,
        id: TypeId,
        name: &str,
        flags: &wit_bindgen_core::wit_parser::Flags,
        docs: &wit_bindgen_core::wit_parser::Docs,
    ) {
        let ty = &self.resolve.types[id];
        let guest_export = self.is_exported_type(ty);
        let namespc = namespace(self.resolve, &ty.owner, guest_export, &*self.r#gen);
        if self.r#gen.is_first_definition(&namespc, name) {
            self.r#gen.h_src.change_namespace(&namespc);
            Self::docs(&mut self.r#gen.h_src.src, docs);
            let pascal = name.to_pascal_case();
            let int_repr = wit_bindgen_c::int_repr(wit_bindgen_c::flags_repr(flags));
            uwriteln!(self.r#gen.h_src.src, "enum class {pascal} : {int_repr} {{");
            uwriteln!(self.r#gen.h_src.src, "k_None = 0,");
            for (n, field) in flags.flags.iter().enumerate() {
                Self::docs(&mut self.r#gen.h_src.src, &field.docs);
                let fname = to_c_ident(&field.name).to_pascal_case();
                uwriteln!(self.r#gen.h_src.src, "k{fname} = (1ULL<<{n}),");
            }
            uwriteln!(self.r#gen.h_src.src, "}};");
            uwriteln!(
                self.r#gen.h_src.src,
                r#"static inline {pascal} operator|({pascal} a, {pascal} b) {{ return {pascal}({int_repr}(a)|{int_repr}(b)); }}
        static inline {pascal} operator&({pascal} a, {pascal} b) {{ return {pascal}({int_repr}(a)&{int_repr}(b)); }}"#
            );
        }
    }

    fn type_tuple(
        &mut self,
        _id: TypeId,
        _name: &str,
        _flags: &wit_bindgen_core::wit_parser::Tuple,
        _docs: &wit_bindgen_core::wit_parser::Docs,
    ) {
        // I assume I don't need to do anything ...
    }

    fn type_variant(
        &mut self,
        id: TypeId,
        name: &str,
        variant: &wit_bindgen_core::wit_parser::Variant,
        docs: &wit_bindgen_core::wit_parser::Docs,
    ) {
        let ty = &self.resolve.types[id];
        let guest_export = self.is_exported_type(ty);
        let namespc = namespace(self.resolve, &ty.owner, guest_export, &*self.r#gen);
        if self.r#gen.is_first_definition(&namespc, name) {
            self.r#gen.h_src.change_namespace(&namespc);
            Self::docs(&mut self.r#gen.h_src.src, docs);
            let pascal = name.to_pascal_case();
            uwriteln!(self.r#gen.h_src.src, "struct {pascal} {{");
            let mut inner_namespace = namespc.clone();
            inner_namespace.push(pascal.clone());
            let mut all_types = String::new();
            for case in variant.cases.iter() {
                Self::docs(&mut self.r#gen.h_src.src, &case.docs);
                let mut case_pascal = to_c_ident(&case.name).to_pascal_case();
                if case_pascal == pascal {
                    case_pascal.push('_');
                }
                if !all_types.is_empty() {
                    all_types += ", ";
                }
                all_types += &case_pascal;
                uwrite!(self.r#gen.h_src.src, "struct {case_pascal} {{");
                if let Some(ty) = case.ty.as_ref() {
                    let typestr = self.type_name(ty, &inner_namespace, Flavor::InStruct);
                    uwrite!(self.r#gen.h_src.src, " {typestr} value; ")
                }
                uwriteln!(self.r#gen.h_src.src, "}};");
            }
            uwriteln!(
                self.r#gen.h_src.src,
                "  std::variant<{all_types}> variants;"
            );
            uwriteln!(self.r#gen.h_src.src, "}};");
            self.r#gen.dependencies.needs_variant = true;
        }
    }

    fn type_option(
        &mut self,
        _id: TypeId,
        _name: &str,
        _payload: &wit_bindgen_core::wit_parser::Type,
        _docs: &wit_bindgen_core::wit_parser::Docs,
    ) {
        // nothing to do here
    }

    fn type_result(
        &mut self,
        _id: TypeId,
        _name: &str,
        _result: &wit_bindgen_core::wit_parser::Result_,
        _docs: &wit_bindgen_core::wit_parser::Docs,
    ) {
        // nothing to do here
    }

    fn type_enum(
        &mut self,
        id: TypeId,
        name: &str,
        enum_: &wit_bindgen_core::wit_parser::Enum,
        docs: &wit_bindgen_core::wit_parser::Docs,
    ) {
        let ty = &self.resolve.types[id];
        let guest_export = self.is_exported_type(ty);
        let namespc = namespace(self.resolve, &ty.owner, guest_export, &*self.r#gen);
        if self.r#gen.is_first_definition(&namespc, name) {
            self.r#gen.h_src.change_namespace(&namespc);
            let pascal = name.to_pascal_case();
            Self::docs(&mut self.r#gen.h_src.src, docs);
            let int_t = wit_bindgen_c::int_repr(enum_.tag());
            uwriteln!(self.r#gen.h_src.src, "enum class {pascal} : {int_t} {{");
            for (i, case) in enum_.cases.iter().enumerate() {
                Self::docs(&mut self.r#gen.h_src.src, &case.docs);
                uwriteln!(
                    self.r#gen.h_src.src,
                    " k{} = {i},",
                    to_c_ident(&case.name).to_pascal_case(),
                );
            }
            uwriteln!(self.r#gen.h_src.src, "}};\n");
        }
    }

    fn type_alias(
        &mut self,
        id: TypeId,
        name: &str,
        alias_type: &wit_bindgen_core::wit_parser::Type,
        docs: &wit_bindgen_core::wit_parser::Docs,
    ) {
        let ty = &self.resolve.types[id];
        let guest_export = self.is_exported_type(ty);
        let namespc = namespace(self.resolve, &ty.owner, guest_export, &*self.r#gen);
        self.r#gen.h_src.change_namespace(&namespc);
        let pascal = name.to_pascal_case();
        Self::docs(&mut self.r#gen.h_src.src, docs);
        let typename = self.type_name(alias_type, &namespc, Flavor::InStruct);
        uwriteln!(self.r#gen.h_src.src, "using {pascal} = {typename};");
    }

    fn type_list(
        &mut self,
        _id: TypeId,
        _name: &str,
        _ty: &wit_bindgen_core::wit_parser::Type,
        _docs: &wit_bindgen_core::wit_parser::Docs,
    ) {
        // nothing to do here
    }

    fn type_fixed_length_list(
        &mut self,
        id: TypeId,
        name: &str,
        ty: &wit_bindgen_core::wit_parser::Type,
        size: u32,
        docs: &wit_bindgen_core::wit_parser::Docs,
    ) {
        let ty_def = &self.resolve.types[id];
        let guest_export = self.is_exported_type(ty_def);
        let namespc = namespace(self.resolve, &ty_def.owner, guest_export, &*self.r#gen);
        self.r#gen.h_src.change_namespace(&namespc);
        let pascal = name.to_pascal_case();
        Self::docs(&mut self.r#gen.h_src.src, docs);
        self.r#gen.dependencies.needs_array = true;
        let inner = self.type_name(ty, &namespc, Flavor::InStruct);
        uwriteln!(
            self.r#gen.h_src.src,
            "using {pascal} = std::array<{inner}, {size}>;"
        );
    }

    fn type_map(
        &mut self,
        _id: TypeId,
        _name: &str,
        _key: &wit_bindgen_core::wit_parser::Type,
        _value: &wit_bindgen_core::wit_parser::Type,
        _docs: &wit_bindgen_core::wit_parser::Docs,
    ) {
        // nothing to do here
    }

    fn type_builtin(
        &mut self,
        _id: TypeId,
        _name: &str,
        _ty: &wit_bindgen_core::wit_parser::Type,
        _docs: &wit_bindgen_core::wit_parser::Docs,
    ) {
        todo!()
    }

    fn type_future(&mut self, id: TypeId, name: &str, ty: &Option<Type>, docs: &Docs) {
        let ty_def = &self.resolve.types[id];
        let guest_export = self.is_exported_type(ty_def);
        let namespc = namespace(self.resolve, &ty_def.owner, guest_export, &*self.r#gen);
        self.r#gen.h_src.change_namespace(&namespc);
        let pascal = name.to_pascal_case();
        Self::docs(&mut self.r#gen.h_src.src, docs);
        self.r#gen.dependencies.needs_wit = true;
        let inner = match ty {
            Some(t) => self.type_name(t, &namespc, Flavor::InStruct),
            None => "void".to_string(),
        };
        uwriteln!(
            self.r#gen.h_src.src,
            "using {pascal} = wit::FutureReader<{inner}>;"
        );
    }

    fn type_stream(&mut self, id: TypeId, name: &str, ty: &Option<Type>, docs: &Docs) {
        let ty_def = &self.resolve.types[id];
        let guest_export = self.is_exported_type(ty_def);
        let namespc = namespace(self.resolve, &ty_def.owner, guest_export, &*self.r#gen);
        self.r#gen.h_src.change_namespace(&namespc);
        let pascal = name.to_pascal_case();
        Self::docs(&mut self.r#gen.h_src.src, docs);
        self.r#gen.dependencies.needs_wit = true;
        let inner = match ty {
            Some(t) => self.type_name(t, &namespc, Flavor::InStruct),
            None => "void".to_string(),
        };
        uwriteln!(
            self.r#gen.h_src.src,
            "using {pascal} = wit::StreamReader<{inner}>;"
        );
    }
}

struct FunctionBindgen<'a, 'b> {
    r#gen: &'b mut CppInterfaceGenerator<'a>,
    params: Vec<String>,
    tmp: usize,
    namespace: Vec<String>,
    src: Source,
    block_storage: Vec<wit_bindgen_core::Source>,
    /// intermediate calculations for contained objects
    blocks: Vec<(String, Vec<String>)>,
    payloads: Vec<String>,
    variant: AbiVariant,
    needs_dealloc: bool,
    /// temporary buffers of lists and maps passed to a symmetric import
    needs_argument_buffers: bool,
    /// imported resources borrowed by the arguments of an export
    needs_borrowed_handles: bool,
    has_result: bool,
    leak_on_insertion: Option<String>,
    return_pointer_area_size: ArchitectureSize,
    return_pointer_area_align: Alignment,
    /// `--async-api future`: return areas which must stay alive until the
    /// results of the async import have been lifted
    async_keep_alive: Vec<String>,
}

impl<'a, 'b> FunctionBindgen<'a, 'b> {
    /// Symmetric async exports: delay the call of the user's function while
    /// backpressure is active.
    ///
    /// All arguments have to be lifted before, as the memory of the caller might
    /// be gone afterwards. They belong to the coroutine, which is destroyed (and
    /// drops them) if the caller cancels the call.
    fn wait_for_backpressure(&mut self, operands: &mut [String]) {
        // the variables are part of the coroutine already
        let is_local = |op: &str| {
            let moved = op.strip_prefix("std::move(");
            is_variable(moved.and_then(|v| v.strip_suffix(')')).unwrap_or(op))
        };
        for op in operands.iter_mut().filter(|op| !is_local(op)) {
            let arg = format!("_lifted{}", self.tmp());
            // extends the lifetime of temporaries, but keeps references
            uwriteln!(self.src, "auto&& {arg} = {op};");
            *op = format!("std::forward<decltype({arg})>({arg})");
        }
        uwriteln!(self.src, "co_await wit::detail::wait_for_backpressure();");
    }

    /// Free `ptr` (which can be null) once the callee of a symmetric import is
    /// done with the arguments.
    fn free_after_call(&mut self, ptr: &str) {
        if !self.needs_argument_buffers {
            self.needs_argument_buffers = true;
            self.async_keep_alive.push("_argument_buffers".to_string());
        }
        uwriteln!(self.src, "_argument_buffers->list.push_back({ptr});");
    }

    /// The value `op` was lowered without copying it (to `ptr` and `len`), and
    /// the receiver takes care of the memory.
    ///
    /// The arguments of symmetric imports are only borrowed by the callee.
    fn leak_lowered(&mut self, op: &str, ptr: &str, len: &str) {
        if self.r#gen.r#gen.opts.symmetric {
            match self.variant {
                AbiVariant::GuestImport => return,
                // a std::future outlives the arguments of the function
                AbiVariant::GuestImportAsync => self.free_after_call_if(ptr, &format!("{len} > 0")),
                _ => {}
            }
        }
        uwriteln!(self.src, "{op}.leak();\n");
    }

    /// Async imports are coroutines: complete the lambda which lifts the results
    /// (started by `CallWasm`) and wait for the call. Destroying the coroutine
    /// while it waits cancels the call.
    fn await_import(&mut self, result: Option<&String>) {
        if let Some(result) = result {
            uwriteln!(self.src, "return {};", without_move(result));
        }
        uwriteln!(self.src, "}};");
        if self.r#gen.r#gen.opts.symmetric {
            // the event is null if the call has completed already
            uwriteln!(
                self.src,
                "co_return co_await wit::detail::ImportAwaiter<decltype(_lift)>{{ret, _lift}};"
            );
        } else {
            uwriteln!(
                self.src,
                "co_return co_await wit::detail::ImportAwaiter<decltype(_lift)>{{
                    static_cast<uint32_t>(ret), std::move(_subtask_cleanup), _lift}};"
            );
        }
    }

    fn free_after_call_if(&mut self, ptr: &str, condition: &str) {
        uwriteln!(self.src, "if ({condition}) {{");
        self.free_after_call(ptr);
        uwriteln!(self.src, "}}");
    }

    fn new(r#gen: &'b mut CppInterfaceGenerator<'a>, params: Vec<String>) -> Self {
        Self {
            r#gen,
            params,
            tmp: 0,
            namespace: Default::default(),
            src: Default::default(),
            block_storage: Default::default(),
            blocks: Default::default(),
            payloads: Default::default(),
            variant: AbiVariant::GuestImport,
            needs_dealloc: false,
            needs_argument_buffers: false,
            needs_borrowed_handles: false,
            has_result: false,
            leak_on_insertion: None,
            return_pointer_area_size: Default::default(),
            return_pointer_area_align: Default::default(),
            async_keep_alive: Vec::new(),
        }
    }

    fn tmp(&mut self) -> usize {
        let ret = self.tmp;
        self.tmp += 1;
        ret
    }

    fn tempname(&self, base: &str, idx: usize) -> String {
        format!("{base}{idx}")
    }

    fn push_str(&mut self, s: &str) {
        self.src.push_str(s);
    }

    // fn typename_lift(&self, id: TypeId) -> String {
    //     self.r#gen.type_path(id, true)
    // }

    fn let_results(&mut self, amt: usize, results: &mut Vec<String>) {
        if amt > 0 {
            let tmp = self.tmp();
            let res = format!("result{tmp}");
            self.push_str("auto ");
            self.push_str(&res);
            self.push_str(" = ");
            if amt == 1 {
                results.push(res);
            } else {
                for i in 0..amt {
                    results.push(format!("std::get<{i}>({res})"));
                }
            }
        }
    }

    fn load(
        &mut self,
        ty: &str,
        offset: ArchitectureSize,
        operands: &[String],
        results: &mut Vec<String>,
    ) {
        results.push(format!(
            "*reinterpret_cast<{ty} const*>({} + {})",
            operands[0],
            offset.format(POINTER_SIZE_EXPRESSION)
        ));
    }

    fn load_ext(
        &mut self,
        ty: &str,
        offset: ArchitectureSize,
        operands: &[String],
        results: &mut Vec<String>,
    ) {
        self.load(ty, offset, operands, results);
        let result = results.pop().unwrap();
        results.push(format!("static_cast<int32_t>({result})"));
    }

    fn store(&mut self, ty: &str, offset: ArchitectureSize, operands: &[String]) {
        // the explicit conversion avoids -Wconstant-conversion (e.g. variant
        // discriminants > 127 stored as int8_t), pointers are converted implicitly
        let value = if ty.contains('*') {
            operands[0].clone()
        } else {
            format!("static_cast<{ty}>({})", operands[0])
        };
        uwriteln!(
            self.src,
            "*reinterpret_cast<{ty}*>({} + {}) = {value};",
            operands[1],
            offset.format(POINTER_SIZE_EXPRESSION),
        );
    }

    fn lower_lift(&mut self, payload: Option<&Type>) -> String {
        let typestr = self
            .r#gen
            .optional_type_name(payload, &Vec::new(), Flavor::InStruct);
        let tmpnr = self.r#gen.r#gen.tmp();
        uwriteln!(self.r#gen.r#gen.c_src_head, "struct Lift{tmpnr} {{");
        let symmetric = self.r#gen.r#gen.opts.symmetric;
        let mut bindgen = FunctionBindgen::new(self.r#gen, Vec::new());
        let lift = if let Some(ty) = payload {
            let res = wit_bindgen_core::abi::lift_from_memory(
                bindgen.r#gen.resolve,
                bindgen.r#gen.world(),
                &mut bindgen,
                "ptr".into(),
                ty,
                symmetric,
            );
            format!("{} return {res};", String::from(bindgen.src))
        } else {
            String::new()
        };
        let mut bindgen = FunctionBindgen::new(self.r#gen, Vec::new());
        // GuestImport doesn't leak the objects (string)
        bindgen.variant = AbiVariant::GuestExport;
        let lower = if let Some(ty) = payload {
            wit_bindgen_core::abi::lower_to_memory(
                bindgen.r#gen.resolve,
                bindgen.r#gen.world(),
                &mut bindgen,
                "ptr".into(),
                "value".into(),
                ty,
                symmetric,
            );
            String::from(bindgen.src)
        } else {
            String::new()
        };
        let lowered_size = if let Some(ty) = payload {
            self.r#gen
                .sizes
                .size(ty)
                .format_term(POINTER_SIZE_EXPRESSION, true)
        } else {
            String::from("1")
        };

        // no payload: nothing to lift, a future<void>
        let lower_params = if payload.is_some() {
            format!("{typestr} && value, uint8_t *ptr")
        } else {
            "uint8_t *ptr".to_string()
        };
        uwriteln!(
            self.r#gen.r#gen.c_src_head,
            "static {typestr} lift(uint8_t const* ptr) {{ {lift} }}
                    static void lower({lower_params}) {{ {lower} }}
                    static constexpr size_t SIZE = {lowered_size};"
        );
        uwriteln!(self.r#gen.r#gen.c_src_head, "}};");
        format!("Lift{tmpnr}")
    }

    fn lower_lift_stream(&mut self, payload: Option<&Type>) {
        match payload {
            Some(tp) => {
                if !self.r#gen.lift_lower_defined.insert(*tp) {
                    return;
                }
            }
            None => {
                if std::mem::replace(&mut self.r#gen.r#gen.stream_unit_defined, true) {
                    return;
                }
            }
        }
        let typestr = self.r#gen.stream_payload_type_name(payload, &Vec::new());
        let symmetric = self.r#gen.r#gen.opts.symmetric;
        let mut bindgen = FunctionBindgen::new(self.r#gen, Vec::new());
        let lift = if let Some(ty) = payload {
            let res = wit_bindgen_core::abi::lift_from_memory(
                bindgen.r#gen.resolve,
                bindgen.r#gen.world(),
                &mut bindgen,
                "ptr".into(),
                ty,
                symmetric,
            );
            format!("{} return {res};", String::from(bindgen.src))
        } else {
            String::from("return wit::Void{};")
        };
        let mut bindgen = FunctionBindgen::new(self.r#gen, Vec::new());
        // GuestImport doesn't leak the objects (string)
        bindgen.variant = AbiVariant::GuestExport;
        let lower = if let Some(ty) = payload {
            wit_bindgen_core::abi::lower_to_memory(
                bindgen.r#gen.resolve,
                bindgen.r#gen.world(),
                &mut bindgen,
                "ptr".into(),
                "value".into(),
                ty,
                symmetric,
            );
            String::from(bindgen.src)
        } else {
            String::new()
        };
        let lowered_size = if let Some(ty) = payload {
            self.r#gen
                .sizes
                .size(ty)
                .format_term(POINTER_SIZE_EXPRESSION, true)
        } else {
            String::from("1")
        };

        uwriteln!(self.r#gen.r#gen.c_src_head, "template <>
            const uint32_t wit::StreamProperties<{typestr}>::lowered_size = {lowered_size};
            template <>
            {typestr} wit::StreamProperties<{typestr}>::lift(uint8_t const*ptr) {{ {lift} }}
            template <>
            void wit::StreamProperties<{typestr}>::lower({typestr} && value, uint8_t *ptr) {{ {lower} }}"
        );
    }

    /// Emits a shared return area declaration if needed by this function.
    ///
    /// During code generation, `return_pointer()` may be called multiple times for:
    /// - Indirect parameter storage (when too many/large params)
    /// - Return value storage (when return type is too large)
    ///
    /// **Safety:** This is safe because return pointers are used sequentially:
    /// 1. Parameter marshaling (before call)
    /// 2. Function execution
    /// 3. Return value unmarshaling (after call)
    ///
    /// The scratch space is reused but never accessed simultaneously.
    fn emit_ret_area_if_needed(&self) -> String {
        let mut prefix = String::new();
        if self.variant == AbiVariant::GuestImportAsync && !self.r#gen.r#gen.opts.std_future_api() {
            prefix.push_str(
                "[[maybe_unused]] wit::detail::SubtaskAwaiter::CleanupList _subtask_cleanup;\n",
            );
        }
        if !self.return_pointer_area_size.is_empty() {
            let size_string = self
                .return_pointer_area_size
                .format(POINTER_SIZE_EXPRESSION);
            let tp = match self.return_pointer_area_align {
                Alignment::Bytes(bytes) => match bytes.get() {
                    1 => "uint8_t",
                    2 => "uint16_t",
                    4 => "uint32_t",
                    8 => "uint64_t",
                    // Fallback to uint8_t for unusual alignments (e.g., 16-byte SIMD).
                    // This is safe: the size calculation ensures correct buffer size,
                    // and uint8_t arrays can store any data regardless of alignment.
                    _ => "uint8_t",
                },
                Alignment::Pointer => "uintptr_t",
            };
            let static_var = if self.r#gen.in_guest_import {
                ""
            } else {
                "static "
            };
            format!(
                "{prefix}{static_var}{tp} ret_area[({size_string}+sizeof({tp})-1)/sizeof({tp})];\n"
            )
        } else {
            prefix
        }
    }
}

/// no std::move of locals in return (copy elision)
fn without_move(value: &str) -> &str {
    if value.starts_with("std::move(") && !value.contains('.') {
        &value[9..]
    } else {
        value
    }
}

fn is_variable(arg: &str) -> bool {
    !arg.is_empty() && arg.chars().all(|c| char::is_alphanumeric(c) || c == '_')
}

fn move_if_necessary(arg: &str) -> String {
    // if it is a name of a variable move it
    if is_variable(arg) {
        format!("std::move({arg})")
    } else {
        arg.into()
    }
}

impl<'a, 'b> Bindgen for FunctionBindgen<'a, 'b> {
    type Operand = String;

    fn emit(
        &mut self,
        _resolve: &Resolve,
        inst: &wit_bindgen_core::abi::Instruction<'_>,
        operands: &mut Vec<Self::Operand>,
        results: &mut Vec<Self::Operand>,
    ) {
        let mut top_as = |cvt: &str| {
            results.push(format!("static_cast<{cvt}>({})", operands.pop().unwrap()));
        };

        match inst {
            abi::Instruction::GetArg { nth } => {
                if *nth == 0 && self.params[0].as_str() == "self" {
                    if self.r#gen.in_guest_import {
                        results.push("(*this)".to_string());
                    } else {
                        results.push("(*lookup_resource(self))".to_string());
                    }
                } else {
                    results.push(self.params[*nth].clone());
                }
            }
            abi::Instruction::I32Const { val } => {
                results.push(format!("static_cast<int32_t>({val})"))
            }
            abi::Instruction::Bitcasts { casts } => {
                for (cast, op) in casts.iter().zip(operands) {
                    // let op = op;
                    results.push(self.r#gen.r#gen.perform_cast(op, cast));
                }
            }
            abi::Instruction::ConstZero { tys } => {
                for ty in tys.iter() {
                    match ty {
                        WasmType::I32 => results.push("static_cast<int32_t>(0)".to_string()),
                        WasmType::I64 => results.push("static_cast<int64_t>(0)".to_string()),
                        WasmType::F32 => results.push("0.0f".to_string()),
                        WasmType::F64 => results.push("0.0".to_string()),
                        WasmType::Length => results.push("static_cast<size_t>(0)".to_string()),
                        WasmType::Pointer => results.push("nullptr".to_string()),
                        WasmType::PointerOrI64 => {
                            results.push("static_cast<int64_t>(0)".to_string())
                        }
                    }
                }
            }
            abi::Instruction::I32Load { offset } => {
                let tmp = self.tmp();
                uwriteln!(
                    self.src,
                    "int32_t l{tmp} = *reinterpret_cast<int32_t const*>({} + {offset});",
                    operands[0],
                    offset = offset.format(POINTER_SIZE_EXPRESSION)
                );
                results.push(format!("l{tmp}"));
            }
            abi::Instruction::I32Load8U { offset } => {
                self.load_ext("uint8_t", *offset, operands, results)
            }
            abi::Instruction::I32Load8S { offset } => {
                self.load_ext("int8_t", *offset, operands, results)
            }
            abi::Instruction::I32Load16U { offset } => {
                self.load_ext("uint16_t", *offset, operands, results)
            }
            abi::Instruction::I32Load16S { offset } => {
                self.load_ext("int16_t", *offset, operands, results)
            }
            abi::Instruction::I64Load { offset } => {
                self.load("int64_t", *offset, operands, results)
            }
            abi::Instruction::F32Load { offset } => self.load("float", *offset, operands, results),
            abi::Instruction::F64Load { offset } => self.load("double", *offset, operands, results),
            abi::Instruction::I32Store { offset } => self.store("int32_t", *offset, operands),
            abi::Instruction::I32Store8 { offset } => self.store("int8_t", *offset, operands),
            abi::Instruction::I32Store16 { offset } => self.store("int16_t", *offset, operands),
            abi::Instruction::I64Store { offset } => self.store("int64_t", *offset, operands),
            abi::Instruction::F32Store { offset } => self.store("float", *offset, operands),
            abi::Instruction::F64Store { offset } => self.store("double", *offset, operands),
            abi::Instruction::I32FromChar
            | abi::Instruction::I32FromBool
            | abi::Instruction::I32FromU8
            | abi::Instruction::I32FromS8
            | abi::Instruction::I32FromU16
            | abi::Instruction::I32FromS16
            | abi::Instruction::I32FromU32
            | abi::Instruction::I32FromS32 => top_as("int32_t"),
            abi::Instruction::I64FromU64 | abi::Instruction::I64FromS64 => top_as("int64_t"),
            abi::Instruction::F32FromCoreF32 => top_as("float"),
            abi::Instruction::F64FromCoreF64 => top_as("double"),
            abi::Instruction::S8FromI32 => top_as("int8_t"),
            abi::Instruction::U8FromI32 => top_as("uint8_t"),
            abi::Instruction::S16FromI32 => top_as("int16_t"),
            abi::Instruction::U16FromI32 => top_as("uint16_t"),
            abi::Instruction::S32FromI32 => top_as("int32_t"),
            abi::Instruction::U32FromI32 => top_as("uint32_t"),
            abi::Instruction::S64FromI64 => top_as("int64_t"),
            abi::Instruction::U64FromI64 => top_as("uint64_t"),
            abi::Instruction::CharFromI32 => top_as("uint32_t"),
            abi::Instruction::CoreF32FromF32 => top_as("float"),
            abi::Instruction::CoreF64FromF64 => top_as("double"),
            abi::Instruction::BoolFromI32 => top_as("bool"),
            abi::Instruction::ListCanonLower { realloc, .. } => {
                let tmp = self.tmp();
                let val = format!("_vec{tmp}");
                let ptr = format!("_ptr{tmp}");
                let len = format!("_len{tmp}");
                self.push_str(&format!("auto&& {} = {};\n", val, operands[0]));

                let const_cast = format!("const_cast<{}>", self.r#gen.r#gen.opts.ptr_type());
                self.push_str(&format!(
                    "auto {ptr} = {const_cast}(reinterpret_cast<const {}>({val}.data()));\n",
                    self.r#gen.r#gen.opts.ptr_type(),
                ));
                self.push_str(&format!(
                    "auto {len} = static_cast<size_t>({val}.size());\n"
                ));

                if realloc.is_none() {
                    results.push(ptr);
                } else {
                    self.leak_lowered(&operands[0], &ptr, &len);
                    results.push(ptr);
                }
                results.push(len);
            }
            abi::Instruction::StringLower { realloc } => {
                let tmp = self.tmp();
                let val = format!("_vec{tmp}");
                let ptr = format!("_ptr{tmp}");
                let len = format!("_len{tmp}");
                self.push_str(&format!("auto&& {val} = {};\n", operands[0]));

                let const_cast = format!("const_cast<{}>", self.r#gen.r#gen.opts.ptr_type());
                self.push_str(&format!(
                    "auto {ptr} = {const_cast}(reinterpret_cast<const {}>({val}.data()));\n",
                    self.r#gen.r#gen.opts.ptr_type(),
                ));
                self.push_str(&format!(
                    "auto {len} = static_cast<size_t>({val}.size());\n",
                ));

                if realloc.is_none() {
                    results.push(ptr);
                } else {
                    self.leak_lowered(&operands[0], &ptr, &len);
                    results.push(ptr);
                }
                results.push(len);
            }
            abi::Instruction::ListLower { element, realloc } => {
                let tmp = self.tmp();
                let body = self.blocks.pop().unwrap();
                let val = format!("_vec{tmp}");
                let ptr = format!("_ptr{tmp}",);
                let len = format!("_len{tmp}",);
                self.push_str(&format!("auto&& {val} = {};\n", operands[0]));
                if self.r#gen.r#gen.opts.symmetric || self.variant == AbiVariant::GuestImportAsync {
                    // Natively the layout of the C++ types can differ from the
                    // ABI (e.g. std::tuple and std::string_view of libstdc++
                    // store their elements in reverse), and the arguments of
                    // an import are constant. So don't lower in place.
                    //
                    // Neither for async imports: these own their arguments, and
                    // a handle written in place would be dropped with them,
                    // although it was passed to the callee.
                    let size = self
                        .r#gen
                        .sizes
                        .size(element)
                        .format(POINTER_SIZE_EXPRESSION);
                    let align = self
                        .r#gen
                        .sizes
                        .align(element)
                        .format(POINTER_SIZE_EXPRESSION);
                    let ptr_type = self.r#gen.r#gen.opts.ptr_type();
                    uwriteln!(self.src, "auto {len} = static_cast<size_t>({val}.size());");
                    // Rust needs a nonzero pointer
                    uwriteln!(
                        self.src,
                        "auto {ptr} = reinterpret_cast<{ptr_type}>({len} > 0 ? malloc({len} * ({size})) : reinterpret_cast<void*>({align}));"
                    );
                    uwriteln!(self.src, "for (size_t i = 0; i < {len}; ++i) {{");
                    uwriteln!(self.src, "auto _base = {ptr} + i * ({size});");
                    uwriteln!(self.src, "(void) _base;");
                    uwriteln!(self.src, "auto&& _iter_elem = {val}[i];");
                    uwriteln!(self.src, "{}", body.0);
                    uwriteln!(self.src, "}}");
                    if matches!(
                        self.variant,
                        AbiVariant::GuestImport | AbiVariant::GuestImportAsync
                    ) {
                        self.free_after_call_if(&ptr, &format!("{len} > 0"));
                    } else if realloc.is_some() {
                        // the receiver owns the contents of the elements now,
                        // so only free the storage of the C++ vector
                        uwriteln!(
                            self.src,
                            "if ({len} > 0) {{ free(reinterpret_cast<void*>({}.leak())); }}",
                            operands[0]
                        );
                    }
                    results.push(ptr);
                    results.push(len);
                    return;
                }

                let const_cast = format!("const_cast<{}>", self.r#gen.r#gen.opts.ptr_type());
                self.push_str(&format!(
                    "auto {ptr} = {const_cast}(reinterpret_cast<const {}>({val}.data()));\n",
                    self.r#gen.r#gen.opts.ptr_type(),
                ));
                self.push_str(&format!(
                    "auto {len} = static_cast<size_t>({val}.size());\n",
                ));

                let size = self.r#gen.sizes.size(element);
                self.push_str(&format!("for (size_t i = 0; i < {len}; ++i) {{\n"));
                self.push_str(&format!(
                    "auto _base = {ptr} + i * {size};\n",
                    size = size.format(POINTER_SIZE_EXPRESSION)
                ));
                self.push_str(&format!("auto&& _iter_elem = {val}[i];\n"));
                self.push_str(&format!("{}\n", body.0));
                self.push_str("}\n");
                if realloc.is_none() {
                    results.push(ptr);
                } else {
                    uwriteln!(self.src, "{}.leak();\n", operands[0]);
                    results.push(ptr);
                }
                results.push(len);
            }
            abi::Instruction::ListCanonLift { element, .. } => {
                let tmp = self.tmp();
                let len = format!("_len{tmp}");
                let inner = self
                    .r#gen
                    .type_name(element, &self.namespace, Flavor::InStruct);
                self.push_str(&format!("auto {} = {};\n", len, operands[1]));
                let result = {
                    let variant = match self.variant {
                        AbiVariant::GuestImportAsync => AbiVariant::GuestImport,
                        AbiVariant::GuestExportAsync | AbiVariant::GuestExportAsyncStackful => {
                            AbiVariant::GuestExport
                        }
                        v => v,
                    };
                    match (
                        variant,
                        self.r#gen.r#gen.opts.api_style,
                        self.r#gen.r#gen.opts.symmetric,
                    ) {
                        (AbiVariant::GuestExport, APIStyle::Symmetric, true) => format!(
                            "wit::span<{inner} const>(reinterpret_cast<{inner}*>({}), {len})",
                            operands[0]
                        ),
                        (AbiVariant::GuestExport, APIStyle::Symmetric, false) => format!(
                            "wit::vector<{inner} const>(reinterpret_cast<{inner}*>({}), {len}).get_view()",
                            operands[0]
                        ),
                        (AbiVariant::GuestExport, APIStyle::Asymmetric, true) => format!(
                            "wit::vector<{inner}>::from_view(wit::span<{inner} const>(reinterpret_cast<{inner} const *>({}), {len}))",
                            operands[0]
                        ),
                        (AbiVariant::GuestImport, _, _)
                        | (AbiVariant::GuestExport, APIStyle::Asymmetric, false) => {
                            format!("wit::vector<{inner}>(({inner}*)({}), {len})", operands[0])
                        }
                        (_, _, _) => todo!(),
                    }
                };
                results.push(result);
            }
            abi::Instruction::StringLift => {
                let tmp = self.tmp();
                let len = format!("_len{tmp}");
                uwriteln!(self.src, "auto {} = {};\n", len, operands[1]);
                let result = if self.r#gen.r#gen.opts.symmetric
                    && self.r#gen.r#gen.opts.api_style == APIStyle::Asymmetric
                    && matches!(
                        self.variant,
                        AbiVariant::GuestExport
                            | AbiVariant::GuestExportAsync
                            | AbiVariant::GuestExportAsyncStackful
                    ) {
                    // the caller keeps ownership of the argument, copy it
                    uwriteln!(
                        self.src,
                        "auto string{tmp} = wit::string::from_view(std::string_view(reinterpret_cast<char const *>({}), {len}));\n",
                        operands[0]
                    );
                    format!("std::move(string{tmp})")
                } else if self.r#gen.r#gen.opts.api_style == APIStyle::Symmetric
                    && matches!(self.variant, AbiVariant::GuestExport)
                {
                    if self.r#gen.r#gen.opts.api_style == APIStyle::Symmetric
                        && matches!(self.variant, AbiVariant::GuestExport)
                        && !self.r#gen.r#gen.opts.symmetric
                    {
                        assert!(self.needs_dealloc);
                        uwriteln!(
                            self.src,
                            "if ({len}>0) _deallocate.push_back({});\n",
                            operands[0]
                        );
                    }
                    format!(
                        "std::string_view(reinterpret_cast<char const*>({}), {len})",
                        operands[0]
                    )
                } else {
                    let constness = if self.r#gen.r#gen.opts.symmetric {
                        " const"
                    } else {
                        ""
                    };
                    format!(
                        "wit::string(reinterpret_cast<char{constness}*>({}), {len})",
                        operands[0]
                    )
                };
                results.push(result);
            }
            abi::Instruction::ListLift { element, .. } => {
                let body = self.blocks.pop().unwrap();
                let tmp = self.tmp();
                let size = self.r#gen.sizes.size(element);
                let _align = self.r#gen.sizes.align(element);
                let flavor = if self.r#gen.r#gen.opts.api_style == APIStyle::Symmetric
                    && matches!(self.variant, AbiVariant::GuestExport)
                {
                    Flavor::BorrowedArgument
                } else {
                    Flavor::InStruct
                };
                let vtype = self.r#gen.type_name(element, &self.namespace, flavor);
                let len = format!("_len{tmp}");
                let base = format!("_base{tmp}");
                let result = format!("_result{tmp}");
                self.push_str(&format!(
                    "auto {base} = {operand0};\n",
                    operand0 = operands[0]
                ));
                self.push_str(&format!(
                    "auto {len} = {operand1};\n",
                    operand1 = operands[1]
                ));
                self.push_str(&format!(
                    r#"auto {result} = wit::vector<{vtype}>::allocate({len});
                    "#,
                ));

                if self.r#gen.r#gen.opts.api_style == APIStyle::Symmetric
                    && matches!(self.variant, AbiVariant::GuestExport)
                    && !self.r#gen.r#gen.opts.symmetric
                {
                    assert!(self.needs_dealloc);
                    self.push_str(&format!("if ({len}>0) _deallocate.push_back({base});\n"));
                }

                uwriteln!(self.src, "for (unsigned i=0; i<{len}; ++i) {{");
                uwriteln!(
                    self.src,
                    "auto _base = {base} + i * {size};",
                    size = size.format(POINTER_SIZE_EXPRESSION)
                );
                uwrite!(self.src, "{}", body.0);
                uwriteln!(
                    self.src,
                    "auto _e{tmp} = {};",
                    move_if_necessary(&body.1[0])
                );
                if let Some(code) = self.leak_on_insertion.take() {
                    assert!(self.needs_dealloc);
                    uwriteln!(self.src, "{code}");
                }
                // inplace construct
                uwriteln!(self.src, "{result}.initialize(i, std::move(_e{tmp}));");
                uwriteln!(self.src, "}}");

                if self.r#gen.r#gen.opts.api_style == APIStyle::Symmetric
                    && matches!(self.variant, AbiVariant::GuestImport)
                    && self.r#gen.r#gen.opts.symmetric
                {
                    // we converted the result, free the returned vector
                    uwriteln!(self.src, "free({base});");
                }
                if self.r#gen.r#gen.opts.api_style == APIStyle::Symmetric
                    && matches!(self.variant, AbiVariant::GuestExport)
                {
                    results.push(format!("{result}.get_const_view()"));
                    if !self.r#gen.r#gen.opts.symmetric
                        || (self.r#gen.r#gen.opts.api_style == APIStyle::Symmetric
                            && matches!(self.variant, AbiVariant::GuestExport))
                    {
                        self.leak_on_insertion.replace(format!(
                            "if ({len}>0) _deallocate.push_back(reinterpret_cast<void*>({result}.leak()));\n"
                        ));
                    }
                } else {
                    results.push(move_if_necessary(&result));
                }
            }
            abi::Instruction::FixedLengthListLift {
                element,
                size,
                id: _,
            } => {
                let tmp = self.tmp();
                let result = format!("_result{tmp}");
                let typename = self
                    .r#gen
                    .type_name(element, &self.namespace, Flavor::InStruct);
                self.push_str(&format!("std::array<{typename}, {size}> {result} = {{",));
                for a in operands.drain(0..(*size as usize)) {
                    self.push_str(&a);
                    self.push_str(", ");
                }
                self.push_str("};\n");
                results.push(result);
            }
            abi::Instruction::FixedLengthListLiftFromMemory {
                element,
                size: elemsize,
                id: _,
            } => {
                let body = self.blocks.pop().unwrap();
                let tmp = self.tmp();
                let vec = format!("_array{tmp}");
                let source = operands[0].clone();
                let size = self.r#gen.sizes.size(element);
                let size_str = size.format(POINTER_SIZE_EXPRESSION);
                let typename = self
                    .r#gen
                    .type_name(element, &self.namespace, Flavor::InStruct);
                let ptr_type = self.r#gen.r#gen.opts.ptr_type();
                self.push_str(&format!("std::array<{typename}, {elemsize}> {vec};\n"));
                self.push_str(&format!(
                    "{{
                    {ptr_type} _outer_base = {source};\n"
                ));
                let source: String = "_outer_base".into();
                // let vec: String = "outer_vec".into();
                self.push_str(&format!("for (unsigned i = 0; i<{elemsize}; ++i) {{\n",));
                self.push_str(&format!("{ptr_type} _base = {source} + i * {size_str};\n"));
                self.push_str(&body.0);
                self.push_str(&format!("{vec}[i] = {};", body.1[0]));
                self.push_str("\n}\n}\n");
                results.push(vec);
            }
            abi::Instruction::FixedLengthListLower {
                element: _,
                size,
                id: _,
            } => {
                for i in 0..(*size as usize) {
                    results.push(format!("{}[{i}]", operands[0]));
                }
            }
            abi::Instruction::FixedLengthListLowerToMemory {
                element,
                size: elemsize,
                id: _,
            } => {
                let body = self.blocks.pop().unwrap();
                let vec = operands[0].clone();
                let target = operands[1].clone();
                let size = self.r#gen.sizes.size(element);
                let size_str = size.format(POINTER_SIZE_EXPRESSION);
                let typename = self
                    .r#gen
                    .type_name(element, &self.namespace, Flavor::InStruct);
                let ptr_type = self.r#gen.r#gen.opts.ptr_type();
                self.push_str(&format!(
                    "{{
                    {ptr_type} _outer_base = {target};\n"
                ));
                let target: String = "_outer_base".into();
                self.push_str(&format!(
                    "std::array<{typename}, {elemsize}>& _outer_vec = {vec};\n"
                ));
                let vec: String = "_outer_vec".into();
                self.push_str(&format!("for (unsigned i = 0; i<{vec}.size(); ++i) {{\n",));
                self.push_str(&format!(
                    "{ptr_type} _base = {target} + i * {size_str};
                     {typename}& _iter_elem = {vec}[i];\n"
                ));
                self.push_str(&body.0);
                self.push_str("\n}\n}\n");
            }
            abi::Instruction::IterElem { .. } => results.push("_iter_elem".to_string()),
            abi::Instruction::IterBasePointer => results.push("_base".to_string()),
            abi::Instruction::RecordLower { record, .. } => {
                let op = &operands[0];
                for f in record.fields.iter() {
                    results.push(format!("({}).{}", op, to_c_ident(&f.name)));
                }
            }
            abi::Instruction::RecordLift { record, ty, .. } => {
                let mut result =
                    self.r#gen
                        .type_name(&Type::Id(*ty), &self.namespace, Flavor::InStruct);
                result.push('{');
                for (_field, val) in record.fields.iter().zip(operands) {
                    result.push_str(&(move_if_necessary(val) + ", "));
                }
                result.push('}');
                results.push(result);
            }
            abi::Instruction::HandleLower {
                handle: Handle::Own(ty),
                ..
            } => {
                let op = &operands[0];

                if matches!(self.variant, AbiVariant::GuestImport) {
                    results.push(format!("{op}.into_handle()"));
                } else if self.variant == AbiVariant::GuestImportAsync
                    && !self.r#gen.r#gen.opts.symmetric
                {
                    // we still own it if the call is cancelled before it starts
                    results.push(format!(
                        "wit::detail::into_subtask_handle({op}, _subtask_cleanup)"
                    ));
                } else {
                    // Check if this is an imported or exported resource
                    let resource_ty = &self.r#gen.resolve.types[*ty];
                    let resource_ty = match &resource_ty.kind {
                        TypeDefKind::Type(Type::Id(id)) => &self.r#gen.resolve.types[*id],
                        _ => resource_ty,
                    };
                    let is_exported = self.r#gen.is_exported_type(resource_ty);

                    if is_exported {
                        // Exported resources use .release()->handle
                        results.push(format!("{op}.release()->handle"));
                    } else {
                        // Imported resources use .into_handle()
                        results.push(format!("{op}.into_handle()"));
                    }
                }
            }
            abi::Instruction::HandleLower {
                handle: Handle::Borrow(_),
                ..
            } => {
                let op = &operands[0];
                if op == "(*this)" {
                    // TODO is there a better way to decide?
                    results.push(format!("{op}.get_handle()"));
                } else {
                    results.push(format!("{op}.get().get_handle()"));
                }
            }
            abi::Instruction::HandleLift { handle, .. } => {
                let op = &operands[0];
                match handle {
                    Handle::Own(ty) => match self.variant {
                        // stream/future payloads of exported resources are lifted with the import variant
                        AbiVariant::GuestImport | AbiVariant::GuestImportAsync
                            if !{
                                let rt = &self.r#gen.resolve.types[*ty];
                                let rt = match &rt.kind {
                                    TypeDefKind::Type(Type::Id(id)) => {
                                        &self.r#gen.resolve.types[*id]
                                    }
                                    _ => rt,
                                };
                                self.r#gen.is_exported_type(rt)
                            } =>
                        {
                            results.push(format!("wit::{RESOURCE_IMPORT_BASE_CLASS_NAME}{{{op}}}"))
                        }
                        _ => {
                            let tmp = self.tmp();
                            let var = self.tempname("obj", tmp);
                            let tname = self.r#gen.type_name(
                                &Type::Id(*ty),
                                &self.namespace,
                                Flavor::Argument(self.variant),
                            );

                            // Check if this is an imported or exported resource
                            let resource_ty = &self.r#gen.resolve.types[*ty];
                            let resource_ty = match &resource_ty.kind {
                                TypeDefKind::Type(Type::Id(id)) => &self.r#gen.resolve.types[*id],
                                _ => resource_ty,
                            };
                            let is_exported = self.r#gen.is_exported_type(resource_ty);

                            if is_exported {
                                // Exported resources use ::Owned typedef
                                uwriteln!(
                                    self.src,
                                    "auto {var} = {tname}::Owned({tname}::ResourceRep({op}));"
                                );
                                // The index of the handle changes when it is passed between
                                // components (with the symmetric ABI it is the address).
                                if !self.r#gen.r#gen.opts.symmetric {
                                    uwriteln!(self.src, "{var}->handle = {op};");
                                }
                            } else {
                                // Imported resources construct from ResourceImportBase
                                uwriteln!(
                                    self.src,
                                    "auto {var} = {tname}(wit::{RESOURCE_IMPORT_BASE_CLASS_NAME}{{{op}}});"
                                );
                            }

                            results.push(format!("std::move({var})"))
                        }
                    },
                    Handle::Borrow(ty) => match self.variant {
                        AbiVariant::GuestImport | AbiVariant::GuestImportAsync => {
                            results.push(op.clone())
                        }
                        AbiVariant::GuestExport
                        | AbiVariant::GuestExportAsync
                        | AbiVariant::GuestExportAsyncStackful => {
                            let tname = self.r#gen.type_name(
                                &Type::Id(*ty),
                                &self.namespace,
                                Flavor::Argument(self.variant),
                            );
                            if self.r#gen.is_exported_resource(*ty) {
                                results.push(format!("std::ref(*({tname} *){op})"));
                            } else {
                                // `op` is a handle, not the address of an object
                                self.needs_borrowed_handles = true;
                                results.push(format!(
                                    "std::cref(_borrowed_handles->lift<{tname}>({op}))"
                                ));
                            }
                        }
                    },
                }
            }
            abi::Instruction::TupleLower { tuple, .. } => {
                let op = &operands[0];
                for n in 0..tuple.types.len() {
                    results.push(format!("std::get<{n}>({op})"));
                }
            }
            abi::Instruction::TupleLift { tuple, .. } => {
                let name = format!("tuple{}", self.tmp());
                uwrite!(self.src, "auto {name} = std::tuple<");
                self.src.push_str(
                    &(tuple
                        .types
                        .iter()
                        .map(|t| self.r#gen.type_name(t, &self.namespace, Flavor::InStruct)))
                    .collect::<Vec<_>>()
                    .join(", "),
                );
                self.src.push_str(">(");
                self.src.push_str(
                    &operands
                        .iter()
                        .map(|op| move_if_necessary(op))
                        .collect::<Vec<_>>()
                        .join(", "),
                );
                self.src.push_str(");\n");
                results.push(format!("std::move({name})"));
            }
            abi::Instruction::FlagsLower { flags, ty, .. } => {
                match wit_bindgen_c::flags_repr(flags) {
                    Int::U8 | Int::U16 | Int::U32 => {
                        results.push(format!("static_cast<int32_t>({})", operands.pop().unwrap()));
                    }
                    Int::U64 => {
                        let name =
                            self.r#gen
                                .type_name(&Type::Id(*ty), &self.namespace, Flavor::InStruct);
                        let tmp = self.tmp();
                        let tempname = self.tempname("flags", tmp);
                        uwriteln!(self.src, "{name} {tempname} = {};", operands[0]);
                        results.push(format!(
                            "static_cast<int32_t>(static_cast<uint64_t>({tempname}) & 0xffffffff)"
                        ));
                        results.push(format!(
                            "static_cast<int32_t>((static_cast<uint64_t>({tempname}) >> 32) & 0xffffffff)"
                        ));
                    }
                }
            }
            abi::Instruction::FlagsLift { flags, ty, .. } => {
                let typename =
                    self.r#gen
                        .type_name(&Type::Id(*ty), &self.namespace, Flavor::InStruct);
                match wit_bindgen_c::flags_repr(flags) {
                    Int::U8 | Int::U16 | Int::U32 => {
                        results.push(format!("(({typename}){})", operands.pop().unwrap()));
                    }
                    Int::U64 => {
                        let op0 = &operands[0];
                        let op1 = &operands[1];
                        results.push(format!(
                            "(static_cast<{typename}>(({op0}) | (static_cast<uint64_t>({op1}) << 32)))"
                        ));
                    }
                }
            }
            abi::Instruction::VariantPayloadName => {
                let name = format!("payload{}", self.tmp());
                results.push(name.clone());
                self.payloads.push(name);
            }
            abi::Instruction::VariantLower {
                variant,
                results: result_types,
                ty: var_ty,
                name: _var_name,
                ..
            } => {
                let blocks = self
                    .blocks
                    .drain(self.blocks.len() - variant.cases.len()..)
                    .collect::<Vec<_>>();
                let payloads = self
                    .payloads
                    .drain(self.payloads.len() - variant.cases.len()..)
                    .collect::<Vec<_>>();

                let mut variant_results = Vec::with_capacity(result_types.len());
                for ty in result_types.iter() {
                    let name = format!("variant{}", self.tmp());
                    results.push(name.clone());
                    self.src.push_str(self.r#gen.r#gen.opts.wasm_type(*ty));
                    self.src.push_str(" ");
                    self.src.push_str(&name);
                    self.src.push_str(";\n");
                    variant_results.push(name);
                }

                let expr_to_match = format!("({}).variants.index()", operands[0]);
                let elem_ns =
                    self.r#gen
                        .type_name(&Type::Id(*var_ty), &self.namespace, Flavor::InStruct);

                let var_pascal = self.r#gen.resolve.types[*var_ty]
                    .name
                    .as_ref()
                    .unwrap()
                    .to_pascal_case();

                uwriteln!(
                    self.src,
                    "switch (static_cast<int32_t>({})) {{",
                    expr_to_match
                );
                for (i, ((case, (block, block_results)), payload)) in
                    variant.cases.iter().zip(blocks).zip(payloads).enumerate()
                {
                    uwriteln!(self.src, "case {}: {{", i);
                    if case.ty.is_some() {
                        let mut case_pascal = to_c_ident(&case.name).to_pascal_case();
                        if case_pascal == var_pascal {
                            case_pascal.push('_');
                        }
                        let case = format!("{elem_ns}::{case_pascal}");
                        uwriteln!(
                            self.src,
                            "auto& {} = std::get<{case}>({}.variants).value;",
                            payload,
                            operands[0],
                        );
                    }

                    self.src.push_str(&block);

                    for (name, result) in variant_results.iter().zip(&block_results) {
                        uwriteln!(self.src, "{} = {};", name, result);
                    }
                    self.src.push_str("break;\n}\n");
                }
                self.src.push_str("}\n");
            }
            abi::Instruction::VariantLift { variant, ty, .. } => {
                let blocks = self
                    .blocks
                    .drain(self.blocks.len() - variant.cases.len()..)
                    .collect::<Vec<_>>();

                let var_pascal = self.r#gen.resolve.types[*ty]
                    .name
                    .as_ref()
                    .unwrap()
                    .to_pascal_case();
                let ty = self
                    .r#gen
                    .type_name(&Type::Id(*ty), &self.namespace, Flavor::InStruct);
                let resultno = self.tmp();
                let result = format!("variant{resultno}");

                let op0 = &operands[0];

                // Use std::optional to avoid default constructor issues
                self.r#gen.r#gen.dependencies.needs_optional = true;
                uwriteln!(self.src, "std::optional<{ty}> {result}_opt;");
                uwriteln!(self.src, "switch ({op0}) {{");
                for (i, (case, (block, block_results))) in
                    variant.cases.iter().zip(blocks).enumerate()
                {
                    let mut tp = to_c_ident(&case.name).to_pascal_case();
                    if tp == var_pascal {
                        tp.push('_');
                    }
                    uwriteln!(self.src, "case {i}: {{ {block}");
                    uwriteln!(
                        self.src,
                        "{result}_opt = {ty}{{{{{ty}::{tp}{{{}}}}}}};",
                        move_if_necessary(&block_results.first().cloned().unwrap_or_default())
                    );
                    uwriteln!(self.src, "}} break;");
                }
                uwriteln!(self.src, "}}");
                uwriteln!(self.src, "{ty} {result} = std::move(*{result}_opt);");

                results.push(result);
            }
            abi::Instruction::EnumLower { .. } => {
                results.push(format!("static_cast<int32_t>({})", operands[0]))
            }
            abi::Instruction::EnumLift { ty, .. } => {
                let typename =
                    self.r#gen
                        .type_name(&Type::Id(*ty), &self.namespace, Flavor::InStruct);
                results.push(format!("static_cast<{typename}>({})", &operands[0]));
            }
            abi::Instruction::OptionLower {
                payload,
                results: result_types,
                ..
            } => {
                let (mut some, some_results) = self.blocks.pop().unwrap();
                let (mut none, none_results) = self.blocks.pop().unwrap();
                let some_payload = self.payloads.pop().unwrap();
                let _none_payload = self.payloads.pop().unwrap();

                for (i, ty) in result_types.iter().enumerate() {
                    let tmp = self.tmp();
                    let name = self.tempname("option", tmp);
                    results.push(name.clone());
                    self.src.push_str(self.r#gen.r#gen.opts.wasm_type(*ty));
                    self.src.push_str(" ");
                    self.src.push_str(&name);
                    self.src.push_str(";\n");
                    let some_result = &some_results[i];
                    uwriteln!(some, "{name} = {some_result};");
                    let none_result = &none_results[i];
                    uwriteln!(none, "{name} = {none_result};");
                }

                let op0 = &operands[0];
                let is_function_param = self.params.iter().any(|p| p == op0);
                let value_extract = if matches!(payload, Type::String)
                    && matches!(self.variant, AbiVariant::GuestImport)
                    && !is_function_param
                {
                    // Import from struct/variant field: optional<wit::string> needs .get_view()
                    format!("({op0}).value().get_view()")
                } else {
                    format!("({op0}).value()")
                };
                let bind_some = format!("auto&& {some_payload} = {value_extract};");

                uwrite!(
                    self.src,
                    "\
                    if (({op0}).has_value()) {{
                        {bind_some}
                        {some}}} else {{
                        {none}}}
                    "
                );
            }
            abi::Instruction::OptionLift { payload, .. } => {
                let (some, some_results) = self.blocks.pop().unwrap();
                let (_none, none_results) = self.blocks.pop().unwrap();
                assert!(none_results.is_empty());
                assert!(some_results.len() == 1);
                let flavor = if self.r#gen.r#gen.opts.api_style == APIStyle::Symmetric
                    && matches!(self.variant, AbiVariant::GuestExport)
                {
                    Flavor::BorrowedArgument
                } else {
                    Flavor::InStruct
                };
                let type_name = self.r#gen.type_name(payload, &self.namespace, flavor);
                let full_type = format!("std::optional<{type_name}>");
                let op0 = &operands[0];

                let tmp = self.tmp();
                let resultname = self.tempname("option", tmp);
                let some_value = move_if_necessary(&some_results[0]);
                uwriteln!(
                    self.src,
                    "{full_type} {resultname};
                    if ({op0}) {{
                        {some}
                        {resultname}.emplace({some_value});
                    }}"
                );
                results.push(format!("std::move({resultname})"));
            }
            abi::Instruction::ResultLower {
                results: result_types,
                result,
                ..
            } => {
                let (mut err, err_results) = self.blocks.pop().unwrap();
                let (mut ok, ok_results) = self.blocks.pop().unwrap();
                let err_payload = self.payloads.pop().unwrap();
                let ok_payload = self.payloads.pop().unwrap();

                for (i, ty) in result_types.iter().enumerate() {
                    let tmp = self.tmp();
                    let name = self.tempname("result", tmp);
                    results.push(name.clone());
                    self.src.push_str(self.r#gen.r#gen.opts.wasm_type(*ty));
                    self.src.push_str(" ");
                    self.src.push_str(&name);
                    self.src.push_str(";\n");
                    let ok_result = &ok_results[i];
                    uwriteln!(ok, "{name} = {ok_result};");
                    let err_result = &err_results[i];
                    uwriteln!(err, "{name} = {err_result};");
                }

                let op0 = &operands[0];
                let bind_ok = if result.ok.is_some() {
                    format!("auto&& {ok_payload} = *({op0});")
                } else {
                    String::new()
                };
                let bind_err = if result.err.is_some() {
                    format!("auto&& {err_payload} = ({op0}).error();")
                } else {
                    String::new()
                };

                uwrite!(
                    self.src,
                    "\
                    if (({op0}).has_value()) {{
                        {bind_ok}
                        {ok}}} else {{
                        {bind_err}
                        {err}}}
                    "
                );
            }
            abi::Instruction::ResultLift { result, .. } => {
                let (mut err, err_results) = self.blocks.pop().unwrap();
                let (mut ok, ok_results) = self.blocks.pop().unwrap();
                let mut ok_result = String::new();
                let err_result;
                if result.ok.is_none() {
                    ok.clear();
                } else {
                    ok_result = move_if_necessary(&ok_results[0]);
                }
                if result.err.is_none() {
                    err.clear();
                    self.r#gen.r#gen.dependencies.needs_wit = true;
                    err_result = String::from("wit::Void{}");
                } else {
                    err_result = move_if_necessary(&err_results[0]);
                }
                let ok_type = self.r#gen.optional_type_name(
                    result.ok.as_ref(),
                    &self.namespace,
                    Flavor::InStruct,
                );
                let err_type = result.err.as_ref().map_or(String::from("wit::Void"), |ty| {
                    self.r#gen.type_name(ty, &self.namespace, Flavor::InStruct)
                });
                let full_type = format!("std::expected<{ok_type}, {err_type}>",);
                if result.ok.is_none() {
                    // construct empty ok type
                    ok_result = format!("{full_type}()");
                }
                let err_type = "std::unexpected";
                let operand = &operands[0];

                let tmp = self.tmp();
                let resultname = self.tempname("result", tmp);
                // Use std::optional to avoid default constructor issues with std::expected
                self.r#gen.r#gen.dependencies.needs_optional = true;
                let ok_assign = if result.ok.is_some() {
                    format!("{resultname}_opt.emplace({full_type}({ok_result}));")
                } else {
                    format!("{resultname}_opt.emplace({full_type}());")
                };
                uwriteln!(
                    self.src,
                    "std::optional<{full_type}> {resultname}_opt;
                    if ({operand}==0) {{
                        {ok}
                        {ok_assign}
                    }} else {{
                        {err}
                        {resultname}_opt.emplace({err_type}{{{err_result}}});
                    }}
                    {full_type} {resultname} = std::move(*{resultname}_opt);"
                );
                results.push(format!("std::move({resultname})"));
            }
            abi::Instruction::CallWasm {
                name,
                sig,
                module_prefix,
                func,
            } => {
                let wit_func = *func;
                let module_name = self
                    .r#gen
                    .wasm_import_module
                    .as_ref()
                    .map(|e| {
                        self.r#gen
                            .r#gen
                            .import_prefix
                            .as_ref()
                            .cloned()
                            .unwrap_or_default()
                            + *module_prefix
                            + e
                    })
                    .unwrap();

                let import_name = if self.r#gen.r#gen.opts.symmetric {
                    // symmetric async functions are only distinguished by a suffix
                    format!("{name}{}", symbol_extensions(func))
                } else if self.variant == AbiVariant::GuestImportAsync {
                    format!("[async-lower]{name}")
                } else {
                    name.to_string()
                };

                let func = self.r#gen.declare_import(
                    &module_name,
                    &import_name,
                    &sig.params,
                    &sig.results,
                );

                // ... then call the function with all our operands
                if !sig.results.is_empty() {
                    if self.variant == AbiVariant::GuestImportAsync {
                        self.src.push_str("[[maybe_unused]] auto ret = ");
                    } else {
                        self.src.push_str("auto ret = ");
                    }
                    results.push("ret".to_string());
                }
                self.src.push_str(&func);
                self.src.push_str("(");
                self.src.push_str(
                    &operands
                        .iter()
                        .map(|op| move_if_necessary(op))
                        .collect::<Vec<_>>()
                        .join(", "),
                );
                self.src.push_str(");\n");
                if self.variant == AbiVariant::GuestImportAsync
                    && self.r#gen.r#gen.opts.std_future_api()
                {
                    // the event is null if the call has completed already,
                    // the rest of the function lifts the results (closed by
                    // `Return`)
                    let result_type = match &wit_func.result {
                        Some(ty) => {
                            self.r#gen
                                .type_name(ty, &self.namespace, Flavor::Result(self.variant))
                        }
                        None => "void".to_string(),
                    };
                    let keep = self
                        .async_keep_alive
                        .iter()
                        .map(|name| format!(", _keep_{name} = {name}"))
                        .collect::<String>();
                    uwriteln!(
                        self.src,
                        "return wit::detail::import_future<{result_type}>(ret, [={keep}]() mutable -> {result_type} {{"
                    );
                } else if self.variant == AbiVariant::GuestImportAsync {
                    // The rest of the function lifts the results (closed by
                    // `await_import`). This is done as well if the call completed,
                    // but the coroutine is destroyed, to drop the results.
                    let result_type = match &wit_func.result {
                        Some(ty) => {
                            self.r#gen
                                .type_name(ty, &self.namespace, Flavor::Result(self.variant))
                        }
                        None => "void".to_string(),
                    };
                    uwriteln!(self.src, "auto _lift = [=]() mutable -> {result_type} {{");
                }
            }
            abi::Instruction::CallInterface { func, async_ } => {
                // dbg!(func);
                let (namespace, func_name_h) = self.r#gen.func_namespace_name(func, true, true);
                if *async_ {
                    let sig =
                        self.r#gen
                            .resolve
                            .wasm_signature(self.r#gen.world(), self.variant, func);
                    let symmetric = self.r#gen.r#gen.opts.symmetric;
                    if symmetric && !self.r#gen.r#gen.opts.std_future_api() {
                        self.wait_for_backpressure(operands);
                    }
                    let task_ret = self.tmp();
                    uwrite!(self.src, "auto task{task_ret} = ");
                    if matches!(
                        func.kind,
                        FunctionKind::Method(_)
                            | FunctionKind::MethodGetter(_)
                            | FunctionKind::MethodSetter(_)
                            | FunctionKind::AsyncMethod(_)
                    ) {
                        let this = operands.remove(0);
                        uwrite!(self.src, "({this}).get().");
                    } else {
                        let mut relative = SourceWithState::default();
                        relative.qualify(&namespace);
                        self.push_str(&relative.src);
                    }
                    self.src.push_str(&func_name_h);
                    self.push_str("(");
                    self.push_str(
                        &operands
                            .iter()
                            .map(|op| move_if_necessary(op))
                            .collect::<Vec<_>>()
                            .join(", "),
                    );
                    self.push_str(");\n");
                    // the caller keeps the ownership with the symmetric ABI
                    if sig.indirect_params && !symmetric {
                        uwriteln!(self.src, "free((void*) (arg0));");
                    }
                    if self.r#gen.r#gen.opts.std_future_api() {
                        // the rest of the function writes the results once
                        // the future is ready (closed in `generate_function`)
                        if func.result.is_some() {
                            let ret = self.tmp();
                            uwriteln!(
                                self.src,
                                "return wit::detail::export_future(std::move(task{task_ret}), [=](auto&& ret{ret}) mutable {{"
                            );
                            results.push(format!("ret{ret}"));
                        } else {
                            uwriteln!(
                                self.src,
                                "return wit::detail::export_future(std::move(task{task_ret}), [=]() mutable {{"
                            );
                        }
                    } else if func.result.is_some() {
                        let ret = self.tmp();
                        uwriteln!(self.src, "auto ret{ret} = co_await task{task_ret};");
                        results.push(format!("ret{ret}"));
                    } else {
                        uwriteln!(self.src, "co_await task{task_ret};");
                    }
                } else {
                    self.let_results(if func.result.is_some() { 1 } else { 0 }, results);
                    if matches!(
                        func.kind,
                        FunctionKind::Method(_)
                            | FunctionKind::MethodGetter(_)
                            | FunctionKind::MethodSetter(_)
                            | FunctionKind::AsyncMethod(_)
                    ) {
                        let this = operands.remove(0);

                        uwrite!(self.src, "({this}).get().");
                    } else {
                        let mut relative = SourceWithState::default();
                        relative.qualify(&namespace);
                        self.push_str(&relative.src);
                    }
                    self.src.push_str(&func_name_h);
                    self.push_str("(");

                    self.push_str(
                        &operands
                            .iter()
                            .map(|op| move_if_necessary(op))
                            .collect::<Vec<_>>()
                            .join(", "),
                    );
                    self.push_str(");\n");
                }
                if self.needs_borrowed_handles {
                    // has to happen before the task returns
                    uwriteln!(self.src, "_borrowed_handles->clear();");
                }
                if self.needs_dealloc {
                    uwriteln!(
                        self.src,
                        "for (auto i: _deallocate) {{ free(i); }}\n
                        _deallocate.clear();"
                    );
                }
            }
            abi::Instruction::Return { amt, .. }
                if self.variant == AbiVariant::GuestImportAsync
                    && self.r#gen.r#gen.opts.std_future_api() =>
            {
                // closes the lambda lifting the results (see `CallWasm`)
                match amt {
                    0 => uwriteln!(self.src, "}});"),
                    _ => {
                        assert!(*amt == operands.len() && *amt == 1);
                        let value = without_move(&operands[0]);
                        uwriteln!(self.src, "return {value};\n}});");
                    }
                }
            }
            abi::Instruction::Return { amt, .. }
                if self.variant == AbiVariant::GuestImportAsync
                    && self.r#gen.r#gen.opts.symmetric =>
            {
                assert!(*amt == operands.len() && *amt <= 1);
                self.await_import(operands.first());
            }
            abi::Instruction::Return { amt, func } => {
                match amt {
                    0 => {}
                    _ => {
                        assert!(*amt == operands.len());
                        // Fallible constructors return expected, not void
                        let is_fallible_constructor = self
                            .r#gen
                            .r#gen
                            .is_fallible_constructor(self.r#gen.resolve, func);

                        match &func.kind {
                            FunctionKind::Constructor(_)
                                if self.r#gen.r#gen.opts.is_only_handle(self.variant)
                                    && !is_fallible_constructor =>
                            {
                                // strange but works
                                if matches!(self.variant, AbiVariant::GuestExport) {
                                    self.src.push_str("this->index = ");
                                } else {
                                    self.src.push_str("this->handle = ");
                                }
                            }
                            _ => self.src.push_str("return "),
                        }
                        if *amt == 1 {
                            if operands[0].starts_with("std::move(") && !operands[0].contains('.') {
                                // remove the std::move due to return value optimization (and complex rules about when std::move harms)
                                self.src.push_str(&operands[0][9..]);
                            } else {
                                self.src.push_str(&operands[0]);
                            }
                        } else {
                            todo!();
                        }
                        if matches!(func.kind, FunctionKind::Constructor(_))
                            && self.r#gen.r#gen.opts.is_only_handle(self.variant)
                            && !is_fallible_constructor
                        {
                            // we wrapped the handle in an object, so unpack it

                            self.src.push_str(".into_handle()");
                        }
                        self.src.push_str(";\n");
                    }
                }
            }
            abi::Instruction::Malloc { .. } => todo!(),
            abi::Instruction::GuestDeallocate { .. } => {
                uwriteln!(self.src, "free(static_cast<void*>({}));", operands[0]);
            }
            abi::Instruction::GuestDeallocateString => {
                uwriteln!(self.src, "if (({}) > 0) {{", operands[1]);
                uwriteln!(
                    self.src,
                    "wit::string::drop_raw(static_cast<void*>({}));",
                    operands[0]
                );
                uwriteln!(self.src, "}}");
            }
            abi::Instruction::GuestDeallocateList { element } => {
                let (body, results) = self.blocks.pop().unwrap();
                assert!(results.is_empty());
                let tmp = self.tmp();
                let ptr = self.tempname("_ptr", tmp);
                let len = self.tempname("_len", tmp);
                uwriteln!(self.src, "uint8_t* {ptr} = {};", operands[0]);
                uwriteln!(self.src, "size_t {len} = {};", operands[1]);
                if !body.trim().is_empty() {
                    let i = self.tempname("i", tmp);
                    uwriteln!(self.src, "for (size_t {i} = 0; {i} < {len}; {i}++) {{");
                    let size = self.r#gen.sizes.size(element);
                    uwriteln!(
                        self.src,
                        "uint8_t* _base = {ptr} + {i} * {size};",
                        size = size.format(POINTER_SIZE_EXPRESSION)
                    );
                    uwriteln!(self.src, "(void) _base;");
                    uwrite!(self.src, "{body}");
                    uwriteln!(self.src, "}}");
                }
                uwriteln!(self.src, "if ({len} > 0) {{");
                uwriteln!(self.src, "free(static_cast<void*>({ptr}));");
                uwriteln!(self.src, "}}");
            }
            abi::Instruction::GuestDeallocateVariant { blocks } => {
                let blocks = self
                    .blocks
                    .drain(self.blocks.len() - blocks..)
                    .collect::<Vec<_>>();

                uwriteln!(
                    self.src,
                    "switch (static_cast<int32_t>({})) {{",
                    operands[0]
                );
                for (i, (block, results)) in blocks.into_iter().enumerate() {
                    assert!(results.is_empty());
                    uwriteln!(self.src, "case {}: {{", i);
                    self.src.push_str(&block);
                    self.src.push_str("break;\n}\n");
                }
                self.src.push_str("}\n");
            }
            abi::Instruction::PointerLoad { offset } => {
                let ptr_type = self.r#gen.r#gen.opts.ptr_type();
                self.load(ptr_type, *offset, operands, results)
            }
            abi::Instruction::LengthLoad { offset } => {
                self.load("size_t", *offset, operands, results)
            }
            abi::Instruction::PointerStore { offset } => {
                let ptr_type = format!("const {}", self.r#gen.r#gen.opts.ptr_type());
                self.store(&ptr_type, *offset, operands)
            }
            abi::Instruction::LengthStore { offset } => self.store("size_t", *offset, operands),
            abi::Instruction::FutureLower { payload, .. }
                if self.r#gen.r#gen.opts.std_future_api() =>
            {
                let lower_lift = self.lower_lift(payload.as_ref());
                results.push(format!(
                    "lower_future<{}, {lower_lift}>(std::move({}))",
                    self.r#gen.optional_type_name(
                        payload.as_ref(),
                        &self.namespace,
                        Flavor::InStruct
                    ),
                    operands[0]
                ));
            }
            abi::Instruction::FutureLift { payload, .. }
                if self.r#gen.r#gen.opts.std_future_api() =>
            {
                let lower_lift = self.lower_lift(payload.as_ref());
                results.push(format!(
                    "lift_future<{}, {lower_lift}>({})",
                    self.r#gen.optional_type_name(
                        payload.as_ref(),
                        &self.namespace,
                        Flavor::InStruct
                    ),
                    operands[0]
                ));
            }
            abi::Instruction::StreamLower { payload, .. }
                if self.r#gen.r#gen.opts.std_future_api() =>
            {
                self.lower_lift_stream(payload.as_ref());
                results.push(format!(
                    "lower_stream<{}>(std::move({}))",
                    self.r#gen
                        .stream_payload_type_name(payload.as_ref(), &self.namespace),
                    operands[0]
                ));
            }
            abi::Instruction::StreamLift { payload, .. }
                if self.r#gen.r#gen.opts.std_future_api() =>
            {
                self.lower_lift_stream(payload.as_ref());
                results.push(format!(
                    "lift_stream<{}>({})",
                    self.r#gen
                        .stream_payload_type_name(payload.as_ref(), &self.namespace),
                    operands[0]
                ));
            }
            abi::Instruction::FutureLower { .. } if self.r#gen.r#gen.opts.symmetric => {
                // the handle of the symmetric stream object, a pointer
                results.push(format!("({}).into_handle()", operands[0]));
            }
            abi::Instruction::FutureLower { .. } => {
                if self.variant == AbiVariant::GuestImportAsync {
                    results.push(format!(
                        "((int32_t) ({}).into_subtask_handle(_subtask_cleanup))",
                        operands[0]
                    ));
                } else {
                    results.push(format!("((int32_t) ({}).into_handle())", operands[0]));
                }
            }
            abi::Instruction::FutureLift { ty, .. } => {
                let ty_name =
                    self.r#gen
                        .type_name(&Type::Id(*ty), &self.namespace, Flavor::InStruct);
                results.push(format!("{ty_name}({})", operands[0]));
            }
            abi::Instruction::StreamLower { .. } if self.r#gen.r#gen.opts.symmetric => {
                // the handle of the symmetric stream object, a pointer
                results.push(format!("({}).into_handle()", operands[0]));
            }
            abi::Instruction::StreamLower { .. } => {
                if self.variant == AbiVariant::GuestImportAsync {
                    results.push(format!(
                        "((int32_t) ({}).into_subtask_handle(_subtask_cleanup))",
                        operands[0]
                    ));
                } else {
                    results.push(format!("((int32_t) ({}).into_handle())", operands[0]));
                }
            }
            abi::Instruction::StreamLift { ty, .. } => {
                let ty_name =
                    self.r#gen
                        .type_name(&Type::Id(*ty), &self.namespace, Flavor::InStruct);
                results.push(format!("{ty_name}({})", operands[0]));
            }
            abi::Instruction::ErrorContextLower { .. } => {
                results.push(format!("((int32_t) ({}).into_handle())", operands[0]));
            }
            abi::Instruction::ErrorContextLift { .. } => {
                self.r#gen.r#gen.dependencies.needs_wit = true;
                results.push(format!("wit::ErrorContext({})", operands[0]));
            }
            abi::Instruction::Flush { amt } => {
                for i in operands.iter().take(*amt) {
                    let tmp = self.tmp();
                    let result = format!("result{tmp}");
                    uwriteln!(self.src, "auto {result} = {};", move_if_necessary(i));
                    results.push(result);
                }
            }
            abi::Instruction::AsyncTaskReturn { name, params } => match self.variant {
                AbiVariant::GuestImportAsync => {
                    self.await_import(operands.first().filter(|_| self.has_result));
                }
                AbiVariant::GuestImport => {
                    if self.has_result && !operands.is_empty() {
                        uwriteln!(self.src, "co_return {};", operands[0]);
                    } else {
                        if !operands.is_empty() {
                            uwriteln!(self.src, "(void) {};", operands[0]);
                        }
                        uwriteln!(self.src, "co_return;");
                    }
                }
                AbiVariant::GuestExport
                | AbiVariant::GuestExportAsync
                | AbiVariant::GuestExportAsyncStackful => {
                    let module_name = format!(
                        "[export]{}",
                        self.r#gen.wasm_import_module.as_deref().unwrap_or("$root")
                    );
                    let wasm_func = self.r#gen.declare_import(&module_name, name, params, &[]);
                    uwriteln!(self.src, "{wasm_func}({});", operands.join(", "));
                    if matches!(
                        self.variant,
                        AbiVariant::GuestExportAsync | AbiVariant::GuestExportAsyncStackful
                    ) {
                        uwriteln!(self.src, "co_return;");
                    }
                }
            },
            abi::Instruction::DropHandle { .. } => {
                uwriteln!(self.src, "(void) {};", operands[0]);
            }
            abi::Instruction::MapLower {
                key,
                value,
                realloc,
            } => {
                let tmp = self.tmp();
                let body = self.blocks.pop().unwrap();
                let val = format!("map{tmp}");
                let ptr = format!("ptr{tmp}");
                let len = format!("len{tmp}");
                let entry = self.r#gen.sizes.record([*key, *value]);
                let size = entry.size.format(POINTER_SIZE_EXPRESSION);
                let align = entry.align.format(POINTER_SIZE_EXPRESSION);
                // The canonical ABI entry layout can differ from the C++ entry
                // layout (see wit-bindgen#1592), so always allocate a fresh ABI
                // buffer rather than reusing the source map's storage.
                self.push_str(&format!("auto&& {val} = {};\n", operands[0]));
                self.push_str(&format!("auto {len} = {val}.size();\n"));
                uwriteln!(
                    self.src,
                    "auto {ptr} = static_cast<{ptr_type}>({len} > 0 ? cabi_realloc(nullptr, 0, {align}, {len} * {size}) : nullptr);",
                    ptr_type = self.r#gen.r#gen.opts.ptr_type()
                );
                uwriteln!(self.src, "for (size_t i = 0; i < {len}; ++i) {{");
                uwriteln!(self.src, "auto _base = {ptr} + i * {size};");
                uwriteln!(self.src, "(void) _base;");
                uwriteln!(self.src, "auto&& iter_entry = {val}.data()[i];");
                uwriteln!(self.src, "auto&& iter_map_key = iter_entry.first;");
                uwriteln!(self.src, "auto&& iter_map_value = iter_entry.second;");
                uwrite!(self.src, "{}", body.0);
                uwriteln!(self.src, "}}");
                if self.r#gen.r#gen.opts.symmetric
                    && matches!(
                        self.variant,
                        AbiVariant::GuestImport | AbiVariant::GuestImportAsync
                    )
                {
                    // The callee only borrows the arguments, the source map
                    // stays intact.
                    self.free_after_call(&ptr);
                } else if realloc.is_some() {
                    uwriteln!(self.src, "{}.leak();", operands[0]);
                }
                results.push(ptr);
                results.push(len);
            }
            abi::Instruction::MapLift { key, value, .. } => {
                let body = self.blocks.pop().unwrap();
                let tmp = self.tmp();
                let entry = self.r#gen.sizes.record([*key, *value]);
                let size = entry.size.format(POINTER_SIZE_EXPRESSION);
                let flavor = if self.r#gen.r#gen.opts.api_style == APIStyle::Symmetric
                    && matches!(self.variant, AbiVariant::GuestExport)
                {
                    Flavor::BorrowedArgument
                } else {
                    Flavor::InStruct
                };
                let key_type = self.r#gen.type_name(key, &self.namespace, flavor);
                let value_type = self.r#gen.type_name(value, &self.namespace, flavor);
                let len = format!("len{tmp}");
                let base = format!("base{tmp}");
                let result = format!("result{tmp}");
                uwriteln!(self.src, "auto {base} = {};", operands[0]);
                uwriteln!(self.src, "auto {len} = {};", operands[1]);
                uwriteln!(
                    self.src,
                    "auto {result} = wit::unordered_map<{key_type}, {value_type}>::allocate({len});"
                );
                if self.r#gen.r#gen.opts.api_style == APIStyle::Symmetric
                    && matches!(self.variant, AbiVariant::GuestExport)
                {
                    assert!(self.needs_dealloc);
                    uwriteln!(self.src, "if ({len}>0) _deallocate.push_back({base});");
                }
                uwriteln!(self.src, "for (unsigned i=0; i<{len}; ++i) {{");
                uwriteln!(self.src, "auto _base = {base} + i * {size};");
                uwriteln!(self.src, "(void) _base;");
                uwrite!(self.src, "{}", body.0);
                let body_key = &body.1[0];
                let body_value = &body.1[1];
                uwriteln!(
                    self.src,
                    "{result}.initialize(i, std::make_pair({}, {}));",
                    move_if_necessary(body_key),
                    move_if_necessary(body_value)
                );
                uwriteln!(self.src, "}}");

                if self.r#gen.r#gen.opts.api_style == APIStyle::Symmetric
                    && matches!(self.variant, AbiVariant::GuestExport)
                {
                    self.r#gen.r#gen.dependencies.needs_wit = true;
                    self.r#gen.r#gen.dependencies.needs_span = true;
                    results.push(format!(
                        "{}<std::pair<{key_type}, {value_type}> const>({result}.data(), {result}.size())",
                        self.r#gen.r#gen.opts.span_type()
                    ));
                    self.leak_on_insertion.replace(format!(
                        "if ({len}>0) _deallocate.push_back((void*){result}.leak());\n"
                    ));
                } else {
                    results.push(move_if_necessary(&result));
                }
            }
            abi::Instruction::IterMapKey { .. } => {
                results.push("iter_map_key".to_string());
            }
            abi::Instruction::IterMapValue { .. } => {
                results.push("iter_map_value".to_string());
            }
            abi::Instruction::GuestDeallocateMap { key, value } => {
                let (body, results) = self.blocks.pop().unwrap();
                assert!(results.is_empty());
                let tmp = self.tmp();
                let ptr = self.tempname("_ptr", tmp);
                let len = self.tempname("_len", tmp);
                uwriteln!(self.src, "uint8_t* {ptr} = {};", operands[0]);
                uwriteln!(self.src, "size_t {len} = {};", operands[1]);
                if !body.trim().is_empty() {
                    let i = self.tempname("i", tmp);
                    uwriteln!(self.src, "for (size_t {i} = 0; {i} < {len}; {i}++) {{");
                    let entry = self.r#gen.sizes.record([*key, *value]);
                    let size = entry.size.format(POINTER_SIZE_EXPRESSION);
                    uwriteln!(self.src, "uint8_t* _base = {ptr} + {i} * {size};");
                    uwriteln!(self.src, "(void) _base;");
                    uwrite!(self.src, "{body}");
                    uwriteln!(self.src, "}}");
                }
                uwriteln!(self.src, "if ({len} > 0) {{");
                uwriteln!(self.src, "free((void*) ({ptr}));");
                uwriteln!(self.src, "}}");
            }
        }
    }

    fn return_pointer(&mut self, size: ArchitectureSize, align: Alignment) -> Self::Operand {
        let tmp = self.tmp();
        let ptr_type = self.r#gen.r#gen.opts.ptr_type();
        if matches!(
            self.variant,
            AbiVariant::GuestImportAsync
                | AbiVariant::GuestExportAsync
                | AbiVariant::GuestExportAsyncStackful
        ) {
            if size.is_empty() {
                uwriteln!(self.src, "{ptr_type} ptr{tmp} = nullptr;");
            } else if self.r#gen.r#gen.opts.std_future_api()
                && self.variant == AbiVariant::GuestImportAsync
            {
                // the function returns before the callee has written the
                // results, so the area lives on the heap
                uwriteln!(
                    self.src,
                    "auto ret_area{tmp} = std::make_shared<wit::detail::RetArea<{size}, {align}>>();",
                    align = align.format(POINTER_SIZE_EXPRESSION),
                    size = size.format(POINTER_SIZE_EXPRESSION),
                );
                uwriteln!(self.src, "{ptr_type} ptr{tmp} = ret_area{tmp}->data;");
                self.async_keep_alive.push(format!("ret_area{tmp}"));
            } else {
                uwriteln!(
                    self.src,
                    "alignas({align}) uint8_t ret_area{tmp}[{size}];",
                    align = align.format(POINTER_SIZE_EXPRESSION),
                    size = size.format(POINTER_SIZE_EXPRESSION),
                );
                uwriteln!(
                    self.src,
                    "{ptr_type} ptr{tmp} = ({ptr_type})(&ret_area{tmp});"
                );
            }
            return format!("ptr{tmp}");
        }

        // Track maximum return area requirements
        self.return_pointer_area_size = self.return_pointer_area_size.max(size);
        self.return_pointer_area_align = self.return_pointer_area_align.max(align);

        // Generate pointer to shared ret_area
        uwriteln!(
            self.src,
            "{ptr_type} ptr{tmp} = reinterpret_cast<{ptr_type}>(&ret_area);"
        );

        format!("ptr{tmp}")
    }

    fn push_block(&mut self) {
        let prev = core::mem::take(&mut self.src);
        self.block_storage.push(prev);
    }

    fn finish_block(&mut self, operands: &mut Vec<Self::Operand>) {
        let to_restore = self.block_storage.pop().unwrap();
        let src = core::mem::replace(&mut self.src, to_restore);
        self.blocks.push((src.into(), core::mem::take(operands)));
    }

    fn sizes(&self) -> &wit_bindgen_core::wit_parser::SizeAlign {
        &self.r#gen.sizes
    }

    fn is_list_canonical(
        &self,
        resolve: &Resolve,
        ty: &wit_bindgen_core::wit_parser::Type,
    ) -> bool {
        if !resolve.all_bits_valid(ty) {
            return false;
        }
        if self.r#gen.r#gen.opts.symmetric && contains_tuple(resolve, ty) {
            // the order of the elements of std::tuple depends on the library
            return false;
        }
        match ty {
            Type::Id(id) => !self.r#gen.r#gen.types.get(*id).has_resource,
            _ => true,
        }
    }
}

/// Whether a type for which all bits are valid contains a tuple
fn contains_tuple(resolve: &Resolve, ty: &Type) -> bool {
    let Type::Id(id) = ty else {
        return false;
    };
    match &resolve.types[*id].kind {
        TypeDefKind::Tuple(_) => true,
        TypeDefKind::Type(ty) | TypeDefKind::FixedLengthList(ty, _) => contains_tuple(resolve, ty),
        TypeDefKind::Record(r) => r.fields.iter().any(|f| contains_tuple(resolve, &f.ty)),
        _ => false,
    }
}

/// This describes the common ABI function referenced or implemented, the C++ side might correspond to a different type
enum SpecialMethod {
    None,
    ResourceDrop, // ([export]) [resource-drop]
    ResourceNew,  // [export][resource-new]
    ResourceRep,  // [export][resource-rep]
    Dtor,         // [dtor] (guest export only)
    Allocate,     // internal: allocate new object (called from generated code)
}

fn is_special_method(func: &Function) -> SpecialMethod {
    if matches!(func.kind, FunctionKind::Static(_)) {
        if func.name.starts_with("[resource-drop]") {
            SpecialMethod::ResourceDrop
        } else if func.name.starts_with("[resource-new]") {
            SpecialMethod::ResourceNew
        } else if func.name.starts_with("[resource-rep]") {
            SpecialMethod::ResourceRep
        } else if func.name.starts_with("[dtor]") {
            SpecialMethod::Dtor
        } else if func.name == "$alloc" {
            SpecialMethod::Allocate
        } else {
            SpecialMethod::None
        }
    } else {
        SpecialMethod::None
    }
}

/// Sort the specified types topologically, taking the parameter and result
/// types of resource functions into consideration.
fn reaches_hard(resolve: &Resolve, start: TypeId, targets: &HashSet<TypeId>) -> bool {
    struct HardChecker<'a> {
        targets: &'a HashSet<TypeId>,
        seen: HashSet<TypeId>,
        found: bool,
    }

    impl TypeIdVisitor for HardChecker<'_> {
        fn before_visit_type_id(&mut self, id: TypeId) -> bool {
            if self.found {
                return false;
            }
            if self.targets.contains(&id) {
                self.found = true;
                return false;
            }
            self.seen.insert(id)
        }
    }

    let mut checker = HardChecker {
        targets,
        seen: HashSet::new(),
        found: false,
    };
    checker.visit_type_id(resolve, start);
    checker.found
}

fn sort_types<'a>(
    resolve: &Resolve,
    types: &'a IndexMap<String, TypeId>,
) -> IndexMap<&'a str, TypeId> {
    struct Visitor<'a> {
        resolve: &'a Resolve,
        sorted: IndexSet<TypeId>,
        active: HashSet<TypeId>,
    }

    impl Visitor<'_> {
        fn visit_soft_type(&mut self, ty: &Type) {
            let Type::Id(tid) = *ty else {
                return;
            };
            if self.sorted.contains(&tid) || self.active.contains(&tid) {
                return;
            }
            if !reaches_hard(self.resolve, tid, &self.active) {
                self.visit_type_id(self.resolve, tid);
                return;
            }
            // `tid` transitively embeds an active resource by value (e.g. a record
            // holding an owned handle to this resource), so a record/variant must be
            // emitted after the resource (relying on its forward declaration). Still
            // unwrap structural wrappers and `using` aliases so inner non-cyclic types
            // (like enums or aliases) are emitted before the resource.
            match &self.resolve.types[tid].kind {
                TypeDefKind::Record(_) | TypeDefKind::Variant(_) | TypeDefKind::Resource => {}
                TypeDefKind::Option(inner) | TypeDefKind::List(inner) => {
                    self.visit_soft_type(inner);
                }
                TypeDefKind::Type(inner) | TypeDefKind::FixedLengthList(inner, _) => {
                    self.visit_soft_type(inner);
                    self.sorted.insert(tid);
                }
                TypeDefKind::Future(inner) | TypeDefKind::Stream(inner) => {
                    if let Some(inner) = inner {
                        self.visit_soft_type(inner);
                    }
                    self.sorted.insert(tid);
                }
                TypeDefKind::Result(r) => {
                    if let Some(ok) = &r.ok {
                        self.visit_soft_type(ok);
                    }
                    if let Some(err) = &r.err {
                        self.visit_soft_type(err);
                    }
                }
                TypeDefKind::Tuple(t) => {
                    for elem in &t.types {
                        self.visit_soft_type(elem);
                    }
                }
                TypeDefKind::Map(k, v) => {
                    self.visit_soft_type(k);
                    self.visit_soft_type(v);
                }
                TypeDefKind::Handle(_) | TypeDefKind::Flags(_) | TypeDefKind::Enum(_) => {
                    self.sorted.insert(tid);
                }
                TypeDefKind::Unknown => unreachable!(),
            }
        }
    }

    impl TypeIdVisitor for Visitor<'_> {
        fn before_visit_type_id(&mut self, id: TypeId) -> bool {
            if self.sorted.contains(&id) || self.active.contains(&id) {
                return false;
            }
            self.active.insert(id);

            let ty = &self.resolve.types[id];
            if let TypeDefKind::Resource = &ty.kind {
                // TypeIdVisitor does not consider the parameter and return
                // types of resource associated functions to be transitive
                // types, so we handle them as soft dependencies (yielding to
                // hard value-layout dependencies if a cycle exists).
                if let TypeOwner::Interface(interface) = ty.owner {
                    for function in self.resolve.interfaces[interface].functions.values() {
                        if let Some(resource) = function.kind.resource()
                            && resource == id
                        {
                            for parameter in &function.params {
                                self.visit_soft_type(&parameter.ty);
                            }

                            if let Some(ty) = function.result {
                                self.visit_soft_type(&ty);
                            }
                        }
                    }
                }
            }

            true
        }

        fn after_visit_type_id(&mut self, id: TypeId) {
            self.active.remove(&id);
            self.sorted.insert(id);
        }
    }

    let mut visitor = Visitor {
        resolve,
        sorted: Default::default(),
        active: Default::default(),
    };

    for &id in types.values() {
        visitor.visit_type_id(resolve, id);
    }

    let names = types
        .iter()
        .map(|(k, v)| (*v, k.as_str()))
        .collect::<HashMap<_, _>>();

    visitor
        .sorted
        .into_iter()
        .filter_map(|v| names.get(&v).map(|k| (*k, v)))
        .collect()
}
